//! The window host: winit event loop, multi-window bookkeeping, and the
//! window-level behavior the CLI/window contract measures.
//!
//! What this owns is the *window host*: how many windows there are, what
//! identity they present to the window manager, what geometry hints they
//! carry, what their titles say, and how a new-window request from another
//! process becomes a window. What it deliberately does not own is what is
//! drawn inside them: the wgpu surface and the rio-vt session, the glyph
//! grid, and input handling all belong elsewhere. Each window therefore
//! holds a [`Surface`] trait object rather than a renderer, so the
//! renderer drops in at one seam
//! ([`WindowHostConfig::surface_factory`]) without either side rewriting the
//! other.
//!
//! The window contract, in full:
//!
//! - initial size 1024x768; minimum size `bankMinimum + crtMinimumWidth` by
//!   240 (see [`crate::geometry`]);
//! - `--fullscreen` and F11 toggle fullscreen, with or without modifiers,
//!   so Konsole's Ctrl+Shift+F11 is the same key;
//! - Ctrl+Shift+N opens a window, Ctrl+Shift+Q closes one;
//! - the last window closing ends the process;
//! - the title is the current channel's title, falling back to the
//!   application's own name until a session supplies one;
//! - the size overlay, in [`crate::overlay`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use term::rio_vt::clipboard::Clipboard;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Size};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

use crate::geometry;
use crate::instance::NewWindow;
use crate::overlay::{GridSize, SizeOverlay};
use crate::workarea;

/// How often the loop wakes while the size badge is visible. The fade
/// animates at 60 Hz, the same assumption `crate::window::EFFECTS_BASE_FRAME`
/// already makes, and it only applies for the 1.2 s the badge is up.
const OVERLAY_FRAME: std::time::Duration = std::time::Duration::from_millis(16);

/// Whatever the renderer hangs inside a window: the wgpu surface and
/// the terminal session behind it.
///
/// The window host forwards the raw window events and decides none of them.
/// It takes its own keyboard shortcuts (F11, Ctrl+Shift+N/Q) first
/// because those are window management, and it tracks the pointer
/// position because winit's button events do not carry one; what any of
/// it *means* (a keystroke's bytes, whether a click marks the screen or
/// reaches the program) is the surface's, since it depends on terminal
/// state the window host cannot see. Every method below has a no-op default,
/// so [`EmptySurface`] and the contract harness ignore the lot.
pub trait Surface {
    /// The window was resized to this physical pixel size.
    fn resized(&mut self, _size: PhysicalSize<u32>) {}
    /// A key went down. The window host has already taken its own shortcuts
    /// (F11, Ctrl+Shift+N/Q); everything left is the surface's.
    fn key_pressed(&mut self, _event: &KeyEvent, _modifiers: ModifiersState) {}
    /// The modifier set changed, in either direction.
    ///
    /// The window host tracks this for its own shortcuts anyway. It is forwarded
    /// because a *release* is a real event for a surface holding a chord: the
    /// channel chord commits when the modifier that was holding it comes up,
    /// and winit reports no key-release for a modifier that the
    /// surface could take instead.
    fn modifiers_changed(&mut self, _modifiers: ModifiersState) {}
    /// The input method said something: composition started or ended, the
    /// pre-edit changed, or a string was committed.
    ///
    /// A separate path from [`Surface::key_pressed`] because it is a separate
    /// event source. While an IME is composing, the keystrokes belong to the
    /// IME and not to the terminal -- winit's X11 backend runs the key through
    /// `XFilterEvent` and does not deliver the ones the IME consumed -- and
    /// what the user meant arrives later, whole, as `Ime::Commit`.
    fn ime(&mut self, _event: &Ime) {}
    /// A mouse button went down at this physical-pixel position.
    ///
    /// winit's `MouseInput` carries no position of its own, so the window host
    /// tracks the last `CursorMoved` per window and passes it here. That
    /// keeps every surface from having to keep the same shadow copy.
    fn mouse_pressed(
        &mut self,
        _button: MouseButton,
        _position: PhysicalPosition<f64>,
        _modifiers: ModifiersState,
    ) {
    }
    /// A mouse button came up. See [`Surface::mouse_pressed`] for where
    /// the position comes from.
    fn mouse_released(
        &mut self,
        _button: MouseButton,
        _position: PhysicalPosition<f64>,
        _modifiers: ModifiersState,
    ) {
    }
    /// The pointer moved to this physical-pixel position.
    fn cursor_moved(&mut self, _position: PhysicalPosition<f64>, _modifiers: ModifiersState) {}
    /// The pointer left the window. winit reports the leaving and not where
    /// the pointer went, and no other event tells a surface its pointer is
    /// no longer over it.
    fn cursor_left(&mut self) {}
    /// The wheel turned.
    fn mouse_wheel(&mut self, _delta: MouseScrollDelta, _modifiers: ModifiersState) {}
    /// The window gained or lost keyboard focus.
    fn focus_changed(&mut self, _focused: bool) {}
    /// Called once per turn of the loop, before it goes back to waiting.
    ///
    /// The PTY is not a winit event source: nothing wakes the loop when
    /// the child writes, so a surface that owns one asks to be woken again
    /// through [`Tick::wake_at`]. A surface with nothing to poll returns
    /// the default and the loop waits, which is what the empty window host the
    /// contract harness drives does.
    fn tick(&mut self) -> Tick {
        Tick::default()
    }
    /// The scale factor changed (a DPI change, or the window moved to
    /// another monitor).
    fn scale_factor_changed(&mut self, _scale_factor: f64) {}
    /// Draw one frame.
    fn redraw(&mut self) {}
    /// The size of one character cell in physical pixels, which the
    /// defaults of [`Surface::grid_size`] and [`Surface::well_minimum`]
    /// divide and multiply by: the 8x16 of a stock VGA text mode, so a
    /// surface with no font still has a grid.
    fn cell_size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new(8, 16)
    }
    /// The grid the glass holds in a window of `window` physical pixels: the
    /// columns and rows the session is given, which the size badge prints.
    ///
    /// The default divides the whole window by [`Surface::cell_size`], which
    /// is the grid of a surface that is all well. A surface that stands its
    /// screen beside a bank, or insets it by a margin and a frame, answers
    /// with the grid it gives its session.
    fn grid_size(&self, window: PhysicalSize<u32>) -> GridSize {
        grid_size(window, self.cell_size())
    }
    /// The channel bank this window keeps at its narrowest, in logical
    /// pixels: the bank term of its minimum-size hint, zero when no bank
    /// stands in it.
    ///
    /// The window's own, like [`Surface::well_minimum`]: whether a bank
    /// stands is this window's state, a fold in one window leaving another's
    /// bank standing.
    fn bank_minimum(&self) -> u32 {
        0
    }
    /// The least screen well this surface will work in, in physical pixels:
    /// the room a `term::FLOOR_COLS` x `term::FLOOR_ROWS` grid takes at the
    /// font it is drawing with, inside the margin and the frame it stands
    /// in, which is what the window's minimum-size hint reserves beside the
    /// channel bank ([`Surface::bank_minimum`]).
    ///
    /// The default answers it for the default cell and no frame, through the
    /// same arithmetic the real surface uses, so a window host whose windows
    /// are empty still carries a floor that means something.
    fn well_minimum(&self) -> PhysicalSize<u32> {
        let cell = self.cell_size();
        let (width, height) = term::Well::new(
            0,
            0,
            1.0,
            term::CellSize::new(cell.width as f32, cell.height as f32),
        )
        .minimum(|_| 0.0);
        PhysicalSize::new(width, height)
    }
    /// The size badge to put on the next frame: its text, and the opacity
    /// [`crate::overlay::SizeOverlay`] has faded it to.
    ///
    /// The window host pushes rather than the surface pulling, because the overlay
    /// is the window host's: it is fed by window resizes and by the loop's own
    /// clock, both of which are window host events, and a surface that reached back
    /// for it would need a handle on the thing that owns it. An opacity of
    /// zero means "draw nothing", so a surface can hold this verbatim and let
    /// [`crate::chrome::Badges`] decide.
    fn set_size_badge(&mut self, _text: &str, _opacity: f32) {}
    /// The title the session wants, if it has one yet.
    fn title(&self) -> Option<String> {
        None
    }
}

/// Builds the surface for a newly created window. The second argument is the
/// destination the window's launch named, if one did: `--ssh` on this
/// process's command line for its first window, or on a second launch's for
/// the window it handed over. A window opened with none starts where sessions
/// start, the `[ssh]` table's default as the settings read when it opens, and
/// resolving that is the factory's because the factory holds the settings.
pub type SurfaceFactory =
    Box<dyn FnMut(&Arc<Window>, Option<&crate::ssh::SshRequest>) -> Box<dyn Surface>>;

/// What a surface wants after one [`Surface::tick`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Tick {
    /// Something changed; draw a frame.
    pub redraw: bool,
    /// Wake the loop no later than this, whatever else happens.
    pub wake_at: Option<Instant>,
    /// The thing behind the window is over (the child exited). The window host
    /// closes the window, and the process with it if it was the last one.
    pub finished: bool,
}

/// A window with nothing in it. This is what the window host runs with until the
/// real renderer is merged in, and what the contract harness
/// drives: every property the contract measures (class, geometry, hints,
/// title, count) is the window host's, not the renderer's.
pub struct EmptySurface;

impl Surface for EmptySurface {}

/// Events the window host's event loop accepts from elsewhere: another thread, or a
/// [`Surface`] that has something to say back to the window host that owns it.
#[derive(Debug, Clone)]
pub enum WindowHostEvent {
    /// Another launch of this binary asked for a window.
    NewWindow(NewWindow),
    /// A surface re-measured the channel bank a window opened next stands
    /// with, in logical pixels (`chassis::Chassis::opening_bank`): a seam
    /// drag re-fitted it, or a settings change moved or hid it.
    ///
    /// This is a surface reaching its window host, because the bank's width is the
    /// chassis's and the size a window opens at is the window host's, which opens
    /// the windows. It names no window and needs none: the width is a setting
    /// every window shares, and a new window opens with its bank whatever the
    /// fold of the window that measured it. Each standing window's own
    /// minimum-size hint is not carried here; the window host asks the window
    /// ([`Surface::bank_minimum`]). A surface holds an `EventLoopProxy`
    /// rather than a `&mut WindowHost` for the ordinary reason: the window host owns the
    /// surface, so the arrow cannot run the other way directly.
    SetBankWidth {
        /// The bank standing at its fit, which sizes a window opened next.
        width: u32,
        /// The bank at its narrowest, which with the well's floor is the
        /// least size that window opens at.
        minimum: u32,
    },
    /// Open the settings window: a right-click, a key binding, or the
    /// application menu's Settings item ([`crate::menu`]).
    ///
    /// The window host answers it because the settings window is one per process,
    /// not one per window ([`crate::settings::SettingsApp`]): a second request
    /// while one is up is declined, from whichever window it came.
    OpenSettings,
    ToggleFontMenu,
    /// A surface's `close_window` chord. The window is the window host's to
    /// remove, and which window is the window host's answer ([`menu_target`]).
    CloseWindow,
    /// The config file changed. A window applies settings only when it draws,
    /// and an unfocused one draws nothing on its own.
    SettingsChanged,
    /// The application menu's Quit item was chosen ([`crate::menu`]).
    ///
    /// Deliberately not AppKit's `terminate:`, which ends the process with
    /// `exit()` and returns to nothing: `instance::Primary` would leave its
    /// socket behind on every Command-Q. Through the loop's own exit,
    /// Command-Q is the same shutdown as the last window closing. The Dock's
    /// Quit and a system log-out still take `terminate:` and still leave the
    /// socket, which the next launch clears as the corpse it is
    /// (`crate::instance`).
    Quit,
}

/// Everything the window host needs to know that it does not decide itself.
pub struct WindowHostConfig {
    /// The binary's basename: WM_CLASS, and the fallback window title.
    pub identity: String,
    /// Whether the first window comes up fullscreen (`--fullscreen`).
    pub fullscreen: bool,
    /// The destination the window this launch opens dials, and that window
    /// only: `--ssh`'s spelling, parsed. `None` leaves it to start where
    /// every other window starts ([`SurfaceFactory`]).
    pub ssh: Option<crate::ssh::SshRequest>,
    /// The channel bank a window opened next stands with, in *logical*
    /// pixels, which the size it opens at reserves beside the well. Zero
    /// under an OSD chassis, which draws no chassis and so no bank: that is
    /// no bank rather than a bank of no width. A fold is not in it,
    /// because a new window opens with its bank.
    ///
    /// On the shipped profile that is 247 px, which is the annunciator's
    /// furniture around twelve characters of the measured lamp cell. A window host
    /// whose windows are empty ([`WindowHostConfig::empty`], the contract
    /// harness's shape) keeps it at zero.
    ///
    /// It moves at runtime, because the seam drag re-fits the strips and the
    /// settings move them: a surface sends [`WindowHostEvent::SetBankWidth`]. A
    /// window standing open is held by its own bank instead
    /// ([`Surface::bank_minimum`]).
    pub bank_width: u32,
    /// The channel bank at its narrowest, in *logical* pixels: its footprint
    /// at the display's least strip, which is the floor a window opened next
    /// opens at (`chassis::Chassis::opening_bank`).
    ///
    /// Apart from [`WindowHostConfig::bank_width`] because the two answer different
    /// questions. The bank's width says how much room the appliance uses and
    /// sizes the window; its least says how much room a window is obliged to
    /// keep, and holding still is the whole of its job: a hint that rose as
    /// the bank widened would grow a window the user had narrowed.
    pub bank_minimum: u32,
    /// The screen well's floor in physical pixels at the scale factor it is
    /// handed, asked for as each window opens --
    /// `crate::window::well_minimum_for` under the settings as they stand, at
    /// the factor of the monitor [`workarea::usable_size`] measured -- for the size the
    /// window opens at: the room the profile's font and frame need for a
    /// `term::FLOOR_COLS` x `term::FLOOR_ROWS` grid. It is the same number the
    /// window's own [`Surface::well_minimum`] answers once it stands, which
    /// is what makes the size it opens at one its hint will not grow. Zero
    /// leaves the default window size alone, which is what a window host whose
    /// windows are empty ([`WindowHostConfig::empty`]) wants.
    ///
    /// It is asked for before the window exists, because that is the only
    /// moment it can be acted on: a window is mapped at the size it was
    /// created with, and a resize asked for between creation and the first
    /// frame is a resize the user watches happen. The rule itself is each
    /// window's own minimum-size hint, which every surface measures against
    /// the font it is drawing with and re-applies as that font moves.
    pub well_minimum: Box<dyn Fn(f64) -> (u32, u32)>,
    /// Builds whatever goes inside a window. Called once per window, so
    /// each window gets its own surface and session.
    pub surface_factory: SurfaceFactory,
    /// The process's one clipboard, made a no-op in `WindowHost::drop` while the
    /// display is still open.
    pub clipboard: Rc<RefCell<Clipboard>>,
}

impl WindowHostConfig {
    /// A window host with empty windows: the shape the contract harness drives.
    pub fn empty(identity: impl Into<String>) -> Self {
        WindowHostConfig {
            identity: identity.into(),
            fullscreen: false,
            ssh: None,
            bank_width: 0,
            bank_minimum: 0,
            well_minimum: Box::new(|_| (0, 0)),
            surface_factory: Box::new(|_, _| Box::new(EmptySurface)),
            clipboard: Rc::new(RefCell::new(Clipboard::new_nop())),
        }
    }
}

struct WindowState {
    window: Arc<Window>,
    surface: Box<dyn Surface>,
    overlay: SizeOverlay,
    /// Whether the surface currently holds a badge to draw, so the clearing
    /// push happens once rather than on every turn of an idle loop.
    badge_shown: bool,
    fullscreen: bool,
    title: String,
    /// The last position `CursorMoved` reported, because `MouseInput`
    /// does not carry one and the surface needs to know where the click
    /// landed.
    cursor: PhysicalPosition<f64>,
    /// The minimum-size hint as this window last carried it. Winit does not
    /// read one back, and both halves of it move at runtime, so the last one
    /// set is kept to tell a hint that moved from a hint asked for again.
    /// Both halves are this window's own, so the window host keeps no copy.
    hint: (u32, u32),
    /// Set as the window leaves fullscreen and spent on the next `Resized`,
    /// which carries the size the window manager restored: see
    /// [`WindowState::lift_to_hint`].
    leaving_fullscreen: bool,
}

impl WindowState {
    /// Re-apply the window's minimum-size hint if either half of it has
    /// moved: this window's bank at its narrowest, which a seam drag, a fold
    /// or a settings change moves, or the well's floor, which the font and
    /// the screen's margin move. The surface answers both.
    ///
    /// A window already under the new hint is resized up to it. A window
    /// manager enforces a minimum size on the next drag, not on the hint
    /// arriving, so a font that grew mid-session would otherwise leave the
    /// window standing at a size the hint says is not allowed.
    fn settle_min_inner_size(&mut self) {
        let floor = self.surface.well_minimum();
        let (min_width, min_height) = chassis::layout::min_inner_size_physical(
            self.surface.bank_minimum(),
            self.window.scale_factor(),
            (floor.width, floor.height),
        );
        if self.hint == (min_width, min_height) {
            return;
        }
        self.hint = (min_width, min_height);
        self.window
            .set_min_inner_size(Some(Size::Physical(PhysicalSize::new(
                min_width, min_height,
            ))));
        self.lift_to_hint(self.window.inner_size());
    }

    /// Asks for the window to be grown to its minimum-size hint, when `now`
    /// is under it.
    ///
    /// Also the way out of fullscreen. A fullscreen window is the screen's
    /// size whatever its hint says, so a hint that rose while it was
    /// fullscreen -- the font grew, or the window was created fullscreen
    /// before its floor was known -- asked for nothing; leaving fullscreen
    /// then hands back the size the window had before, under the hint, and
    /// a window manager enforces a minimum on the next drag, not on a
    /// restore. The restored size is known only from the `Resized` that
    /// follows, so the check waits for it.
    fn lift_to_hint(&self, now: PhysicalSize<u32>) {
        let (min_width, min_height) = self.hint;
        if now.width < min_width || now.height < min_height {
            let _ = self
                .window
                .request_inner_size(Size::Physical(PhysicalSize::new(
                    now.width.max(min_width),
                    now.height.max(min_height),
                )));
        }
    }
}

/// The window host.
pub struct WindowHost {
    config: WindowHostConfig,
    windows: HashMap<WindowId, WindowState>,
    modifiers: ModifiersState,
    last_tick: Instant,
    /// Set once the first window is up, so a `resumed` on a platform that
    /// sends it more than once does not open a second window.
    started: bool,
    /// Which window last took keyboard focus, for the events that name the
    /// application rather than a window: the menu bar's items, which have to
    /// pick a window themselves.
    ///
    /// A record and not an authority. It goes stale, a window being able to
    /// close while focused and macOS being able to leave an application
    /// focused with no window at all, so [`menu_target`] reads it as a
    /// preference over the windows that actually stand.
    focused: Option<WindowId>,
    /// The menu's way back to this loop, taken in [`WindowHost::run`] where the
    /// loop is in hand and handed on at `resumed`.
    menu_proxy: Option<EventLoopProxy<WindowHostEvent>>,
    /// The settings window, which is the process's and outlives the window
    /// that asked for it ([`WindowHostEvent::OpenSettings`]).
    settings: crate::settings::SettingsApp,
}

impl WindowHost {
    pub fn new(config: WindowHostConfig) -> Self {
        WindowHost {
            config,
            windows: HashMap::new(),
            modifiers: ModifiersState::empty(),
            last_tick: Instant::now(),
            started: false,
            focused: None,
            menu_proxy: None,
            settings: crate::settings::SettingsApp::default(),
        }
    }

    /// Builds the event loop the window host runs on, and a proxy for handing
    /// new-window requests to it from the single-instance listener
    /// thread.
    pub fn event_loop(
    ) -> Result<(EventLoop<WindowHostEvent>, EventLoopProxy<WindowHostEvent>), winit::error::EventLoopError>
    {
        let mut builder = EventLoop::<WindowHostEvent>::with_user_event();
        // Before the loop is built, because the menu bar this program puts up
        // goes where winit would otherwise have put its own, a few lines
        // earlier in the same launch. A no-op off macOS (`crate::menu`).
        crate::menu::suppress_default(&mut builder);
        let event_loop = builder.build()?;
        let proxy = event_loop.create_proxy();
        Ok((event_loop, proxy))
    }

    /// Runs until the last window closes.
    pub fn run(
        mut self,
        event_loop: EventLoop<WindowHostEvent>,
    ) -> Result<(), winit::error::EventLoopError> {
        // The menu's way back to this loop, taken here because this is where
        // the loop is in hand and `resumed` is where the menu goes up.
        self.menu_proxy = Some(event_loop.create_proxy());
        event_loop.set_control_flow(ControlFlow::Wait);
        event_loop.run_app(&mut self)
    }

    fn open_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        fullscreen: bool,
        ssh: Option<&crate::ssh::SshRequest>,
    ) {
        // Measured for a fullscreen window too: its inner size is the
        // compositor's while it is fullscreen, but the size it is created at
        // is the one leaving fullscreen restores, and that should be the size
        // a window opened without fullscreen would have had.
        let usable = workarea::usable_size(event_loop);
        let scale_factor = usable.map_or(1.0, |(_, scale_factor)| scale_factor);
        let well_minimum = logical_ceil((self.config.well_minimum)(scale_factor), scale_factor);
        let (width, height) = opening_size(
            (self.config.bank_width + well_minimum.0, well_minimum.1),
            (self.config.bank_minimum + well_minimum.0, well_minimum.1),
            usable,
        );
        log::debug!(
            "opening at {width}x{height} logical, scale factor {scale_factor}, usable {:?}",
            usable.map(|(size, _)| size)
        );

        let mut attributes = WindowAttributes::default()
            .with_title(self.config.identity.clone())
            .with_inner_size(Size::Logical(LogicalSize::new(
                f64::from(width),
                f64::from(height),
            )));

        // The binary's own basename is the application's identity, so a
        // renamed copy is a separate application to the window manager
        // too. Contract item 2 reads exactly this through
        // `xdotool search --class`.
        attributes = with_identity(attributes, &self.config.identity);

        if fullscreen {
            attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }

        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("cannot create a window: {e}");
                return;
            }
        };

        // Off by default in winit, and a terminal that cannot be typed into in
        // Japanese, Chinese or Korean is not a terminal for the people who type
        // in them. Without this call `WindowEvent::Ime` never arrives at
        // all and the composed text is silently dropped -- not degraded,
        // dropped -- exactly the silent-failure shape an IME regression takes.
        window.set_ime_allowed(true);

        let surface = (self.config.surface_factory)(&window, ssh);
        let mut overlay = SizeOverlay::default();
        overlay.resized(surface.grid_size(window.inner_size()));

        let id = window.id();
        let title = self.config.identity.clone();
        let mut state = WindowState {
            window,
            surface,
            overlay,
            badge_shown: false,
            fullscreen,
            title,
            cursor: PhysicalPosition::new(0.0, 0.0),
            hint: (0, 0),
            leaving_fullscreen: false,
        };
        // The hint is applied after creation rather than through the window's
        // attributes: half of it is the surface's font, which is resolved
        // against this window's scale factor, and that exists only once the
        // window is on a monitor.
        state.settle_min_inner_size();
        self.windows.insert(id, state);
    }

    /// Takes the bank a window opened next stands with. Nothing standing
    /// moves: each window's hint is its own bank's
    /// ([`WindowState::settle_min_inner_size`]).
    pub fn set_bank_width(&mut self, width: u32, minimum: u32) {
        self.config.bank_width = width;
        self.config.bank_minimum = minimum;
    }
}

/// Sets the window's WM_CLASS (X11) / app id (Wayland) to the binary's
/// basename. Split out so the non-Linux builds simply do not have it.
#[cfg(all(unix, not(target_os = "macos")))]
fn with_identity(attributes: WindowAttributes, identity: &str) -> WindowAttributes {
    use winit::platform::wayland::WindowAttributesExtWayland;
    use winit::platform::x11::WindowAttributesExtX11;
    // X11's WM_CLASS is (instance, class) and `xdotool search --class`
    // reads the class half; both are set to the identity here.
    let attributes = WindowAttributesExtX11::with_name(attributes, identity, identity);
    WindowAttributesExtWayland::with_name(attributes, identity, identity)
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn with_identity(attributes: WindowAttributes, _identity: &str) -> WindowAttributes {
    attributes
}

/// Which window an application-level request means: the focused one while it
/// still stands, else any window, else none.
///
/// The menu bar is the application's, so a press on it names no window and
/// one has to be chosen. Generic over the id so it can be tested without a
/// display: `WindowId::dummy()` is a single value, and two distinct ids
/// cannot be minted in a unit test.
fn menu_target<Id: Copy + PartialEq>(focused: Option<Id>, open: &[Id]) -> Option<Id> {
    focused
        .filter(|id| open.contains(id))
        .or_else(|| open.first().copied())
}

/// The size a window is created at: the appliance's default, raised
/// to hold the bank the profile asks for beside a terminal grid, then held
/// down to the desktop it has to fit on, then raised again past nothing.
///
/// `want` is that raised default and `floor` the window's own minimum, both in
/// logical pixels, the unit the default size is quoted in and the answer is
/// given in. `usable` is the desktop with its panels taken off, in the
/// physical pixels a monitor is measured in, beside that monitor's scale
/// factor, or `None` where no monitor answered; it is brought to logical
/// pixels rounding down, so a window held to it fits.
///
/// The floor wins over the desktop, deliberately. On a screen too small to
/// hold the least bank beside eighty columns by twenty-four, the window is
/// wider than the desktop and the terminal is a terminal; the alternative is
/// a window that fits the screen and cannot show a grid every curses program
/// assumes it has.
fn opening_size(
    want: (u32, u32),
    floor: (u32, u32),
    usable: Option<((u32, u32), f64)>,
) -> (u32, u32) {
    let (want_w, want_h) = (
        geometry::DEFAULT_SIZE.0.max(want.0),
        geometry::DEFAULT_SIZE.1.max(want.1),
    );
    match usable {
        Some(((usable_w, usable_h), scale_factor)) => {
            let scale = scale_factor.max(f64::EPSILON);
            let usable_w = (f64::from(usable_w) / scale).floor() as u32;
            let usable_h = (f64::from(usable_h) / scale).floor() as u32;
            (
                want_w.min(usable_w).max(floor.0),
                want_h.min(usable_h).max(floor.1),
            )
        }
        None => (want_w, want_h),
    }
}

/// A physical size in logical pixels, rounding up: a window half a physical
/// pixel short of its floor is a window under it.
fn logical_ceil(physical: (u32, u32), scale_factor: f64) -> (u32, u32) {
    let scale = scale_factor.max(f64::EPSILON);
    (
        (f64::from(physical.0) / scale).ceil() as u32,
        (f64::from(physical.1) / scale).ceil() as u32,
    )
}

/// A window's size in character cells, when the whole window is well.
fn grid_size(size: PhysicalSize<u32>, cell: PhysicalSize<u32>) -> GridSize {
    GridSize {
        columns: size.width / cell.width.max(1),
        rows: size.height / cell.height.max(1),
    }
}

impl ApplicationHandler<WindowHostEvent> for WindowHost {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        // Here rather than before the loop ran: macOS puts a menu bar up
        // during `applicationDidFinishLaunching:`, which is the call this
        // event arrives inside, so this is the first moment both on the main
        // thread and past launch.
        if let Some(proxy) = self.menu_proxy.clone() {
            crate::menu::install(&self.config.identity, proxy);
        }
        let fullscreen = self.config.fullscreen;
        let ssh = self.config.ssh.take();
        self.open_window(event_loop, fullscreen, ssh.as_ref());
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: WindowHostEvent) {
        match event {
            WindowHostEvent::NewWindow(request) => {
                // A handoff that named a destination gets it; one that did
                // not, and a window asked for here, starts where sessions
                // start, like any other new window. The handoff crosses as
                // the spelling it was typed as, which is all a command line
                // ever had, so it is parsed here; a spelling that fails to
                // parse is no destination.
                let ssh = request
                    .ssh
                    .as_deref()
                    .and_then(|spec| crate::ssh::SshRequest::parse(spec).ok());
                self.open_window(event_loop, request.fullscreen, ssh.as_ref());
            }
            WindowHostEvent::SetBankWidth { width, minimum } => self.set_bank_width(width, minimum),
            WindowHostEvent::OpenSettings => self.settings.open(&self.config.identity, false),
            WindowHostEvent::ToggleFontMenu => self.settings.open(&self.config.identity, true),
            WindowHostEvent::CloseWindow => {
                let open: Vec<WindowId> = self.windows.keys().copied().collect();
                if let Some(id) = menu_target(self.focused, &open) {
                    self.windows.remove(&id);
                    if self.windows.is_empty() {
                        event_loop.exit();
                    }
                }
            }
            WindowHostEvent::SettingsChanged => {
                for state in self.windows.values() {
                    state.window.request_redraw();
                }
            }
            WindowHostEvent::Quit => event_loop.exit(),
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                self.windows.remove(&window_id);
                if self.windows.is_empty() {
                    event_loop.exit();
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                // Every window, not only the one the event names: a modifier is
                // the keyboard's state and X11 delivers the change to whichever
                // window has the pointer, which need not be the one holding a
                // chord.
                for state in self.windows.values_mut() {
                    state.surface.modifiers_changed(self.modifiers);
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    // Once, so a window manager that keeps a restored window
                    // under its hint is asked once and not on every resize.
                    if state.leaving_fullscreen && !state.fullscreen {
                        state.leaving_fullscreen = false;
                        state.lift_to_hint(size);
                    }
                    state.surface.resized(size);
                    let grid = state.surface.grid_size(size);
                    state.overlay.resized(grid);
                    state.window.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.surface.scale_factor_changed(scale_factor);
                    // Both halves of the hint are in device pixels and the
                    // factor converting them has just changed, so neither
                    // half is the number it was.
                    state.settle_min_inner_size();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.surface.redraw();
                    // The fallback is the application's own name, and it is a
                    // *fallback*, not a floor. A channel that has never set a
                    // title, or one that has just come to the screen after a
                    // titled one, puts the identity back on the window rather
                    // than leaving the last channel's title standing over
                    // somebody else's shell.
                    let title = state
                        .surface
                        .title()
                        .unwrap_or_else(|| self.config.identity.clone());
                    if title != state.title {
                        state.window.set_title(&title);
                        state.title = title;
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed {
                    return;
                }
                match event.physical_key {
                    // Explicit F11: the GNOME platform theme maps the
                    // platform's standard full-screen shortcut to Ctrl+F11,
                    // leaving plain F11 unbound, so it has to be handled
                    // directly here.
                    //
                    // No modifier guard, deliberately: F11 is the full-screen
                    // key whatever is held down with it, which is how
                    // Konsole's `Ctrl+Shift+F11` and GNOME Terminal's bare
                    // `F11` are the same key here. Nothing else in this
                    // build binds a modified F11, and the keytab's own
                    // `\E[23;*~` for it is a sequence no full-screen hand
                    // means to send.
                    PhysicalKey::Code(KeyCode::F11) => {
                        if let Some(state) = self.windows.get_mut(&window_id) {
                            state.fullscreen = !state.fullscreen;
                            state.leaving_fullscreen = !state.fullscreen;
                            state.window.set_fullscreen(
                                state.fullscreen.then(|| Fullscreen::Borderless(None)),
                            );
                            // The surface learns the new size only from the
                            // `Resized` that follows; #21's suspect is that
                            // event arriving late or not at all, and this
                            // line beside `resized`'s own is what shows it.
                            let inner = state.window.inner_size();
                            log::debug!(
                                "fullscreen toggled {}: inner {}x{}",
                                state.fullscreen,
                                inner.width,
                                inner.height
                            );
                        }
                    }
                    // Not one of the window host's own; the surface decides
                    // what it means (the input crate's keytab encoding).
                    _ => {
                        let modifiers = self.modifiers;
                        if let Some(state) = self.windows.get_mut(&window_id) {
                            state.surface.key_pressed(&event, modifiers);
                            // For the same reason the wheel asks: the keytab's
                            // scroll actions move the view with no pty traffic
                            // behind them, so nothing else would ask for the
                            // frame that shows it.
                            state.window.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::Ime(ime) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.surface.ime(&ime);
                    // A commit is text arriving with no keystroke behind it, so
                    // nothing else on this turn of the loop would ask for the
                    // frame that shows what the child echoed back.
                    state.window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let modifiers = self.modifiers;
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.cursor = position;
                    state.surface.cursor_moved(position, modifiers);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.surface.cursor_left();
                }
            }
            WindowEvent::MouseInput {
                state: element_state,
                button,
                ..
            } => {
                let modifiers = self.modifiers;
                if let Some(state) = self.windows.get_mut(&window_id) {
                    let position = state.cursor;
                    match element_state {
                        ElementState::Pressed => {
                            state.surface.mouse_pressed(button, position, modifiers)
                        }
                        ElementState::Released => {
                            state.surface.mouse_released(button, position, modifiers)
                        }
                    }
                    // A click marks or unmarks a selection, which is a
                    // visible change with no PTY traffic behind it, so
                    // nothing else would ask for the frame.
                    state.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let modifiers = self.modifiers;
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.surface.mouse_wheel(delta, modifiers);
                    state.window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if focused {
                    self.focused = Some(window_id);
                } else if self.focused == Some(window_id) {
                    self.focused = None;
                }
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.surface.focus_changed(focused);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let delta = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;

        // The size overlay's state machine is kept fed -- it is a function of
        // elapsed time, and a badge that skipped the seconds it was not drawn
        // in would be wrong the moment something drew it.
        //
        // The wake is back, and only while the badge is on screen. It was
        // dropped when nothing drew the overlay, because waking a core to
        // animate an opacity no pass read was a terminal spinning for nothing;
        // `crate::chrome` reads it now, so the frames that carry the 200 ms fade
        // have to be asked for. Outside those 1.2 seconds this costs nothing:
        // an invisible badge asks for no redraw and no wake, and the loop goes
        // back to waiting exactly as it did before.
        let mut wake_at: Option<Instant> = None;
        let mut finished: Vec<WindowId> = Vec::new();
        for (id, state) in self.windows.iter_mut() {
            state.overlay.tick(delta);
            let opacity = state.overlay.opacity();
            if opacity > 0.0 {
                state.surface.set_size_badge(&state.overlay.text(), opacity);
                state.badge_shown = true;
                state.window.request_redraw();
                let at = now + OVERLAY_FRAME;
                wake_at = Some(wake_at.map_or(at, |cur: Instant| cur.min(at)));
            } else if state.badge_shown {
                // Once, on the way down, and then not again: `text()` formats a
                // string, and doing that every turn of an idle loop to say
                // "still nothing" is the cost this branch exists to avoid.
                state.surface.set_size_badge("", 0.0);
                state.badge_shown = false;
            }
            // The well's floor moves with the font, with the screen's margin
            // and with its frame, and the bank with a drag, a fold and the
            // settings, none of which reaches the window host as an event
            // naming this window. The check is arithmetic over numbers the
            // surface already holds, and the hint is only written when it
            // moved.
            state.settle_min_inner_size();
            let tick = state.surface.tick();
            if tick.redraw {
                state.window.request_redraw();
            }
            if let Some(at) = tick.wake_at {
                wake_at = Some(wake_at.map_or(at, |cur: Instant| cur.min(at)));
            }
            if tick.finished {
                finished.push(*id);
            }
        }
        for id in finished {
            self.windows.remove(&id);
        }
        if self.windows.is_empty() && self.started {
            event_loop.exit();
            return;
        }

        event_loop.set_control_flow(match wake_at {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}

/// On every exit, a panic's too, before the fields holding the display drop.
impl Drop for WindowHost {
    fn drop(&mut self) {
        *self.config.clipboard.borrow_mut() = Clipboard::new_nop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_means_the_focused_window() {
        assert_eq!(menu_target(Some(2), &[1, 2, 3]), Some(2));
    }

    #[test]
    fn a_stale_focus_does_not_name_a_window_that_has_closed() {
        assert_eq!(menu_target(Some(9), &[7, 8]), Some(7));
    }

    #[test]
    fn a_menu_press_with_nothing_focused_still_reaches_a_window() {
        // macOS leaves an application focused with every window minimised,
        // and a menu item that quietly did nothing would be worse than one
        // that picks.
        assert_eq!(menu_target(None, &[7, 8]), Some(7));
    }

    #[test]
    fn a_menu_press_with_no_windows_names_nothing() {
        assert_eq!(menu_target(Some(1), &[] as &[u32]), None);
    }

    /// The macOS menu hands its proxy to an Objective-C action through a
    /// `static`, which holds only while the proxy is `Send + Sync`; winit
    /// makes it so for a payload that is `Send`. This fails to compile on
    /// every platform the moment a variant carries something that is not.
    #[test]
    fn the_window_host_event_stays_sendable_across_the_menu_static() {
        fn assert_shareable<T: Send + Sync>() {}
        assert_shareable::<EventLoopProxy<WindowHostEvent>>();
    }

    #[test]
    fn a_roomy_desktop_leaves_the_opening_size_alone() {
        // 1024x768 is the appliance's own default and this desktop has room
        // for it, so nothing here changes what the window opens at.
        let opened = opening_size((567, 240), (519, 240), Some(((1920, 1080), 1.0)));
        assert_eq!(opened, geometry::DEFAULT_SIZE);
    }

    #[test]
    fn a_profile_wider_than_the_default_opens_at_its_own_width() {
        // The shipped chassis with a font whose grid costs 1018 px with its
        // margin and frame: the window opens at the bank plus that, rather
        // than at 1024 and being grown a frame later.
        let opened = opening_size((1265, 730), (1217, 730), Some(((1920, 1080), 1.0)));
        assert_eq!(opened, (1265, 768));
    }

    #[test]
    fn a_desktop_narrower_than_the_appliance_holds_the_window_down_to_it() {
        let opened = opening_size((1265, 730), (1217, 730), Some(((1152, 864), 1.0)));
        assert_eq!(opened, (1217, 768));
    }

    #[test]
    fn the_terminal_grid_beats_the_desktop_when_the_two_cannot_both_hold() {
        // A netbook screen against a profile whose least bank and eighty
        // columns want more than it has: the window is wider than the
        // desktop, which is the decision this function records.
        let opened = opening_size((1265, 730), (1217, 730), Some(((1024, 600), 1.0)));
        assert_eq!(opened, (1217, 730));
        assert!(opened.0 > 1024 && opened.1 > 600);
    }

    #[test]
    fn a_scale_two_desktop_is_measured_in_the_units_the_window_opens_in() {
        // A 4K monitor at Xft.dpi 192: 3840x2160 device pixels are
        // 1920x1080 logical, room for the profile's width, so the window
        // opens at it and winit doubles it on the way to the screen.
        let opened = opening_size((1265, 730), (1217, 730), Some(((3840, 2160), 2.0)));
        assert_eq!(opened, (1265, 768));
    }

    #[test]
    fn a_scale_two_desktop_narrower_than_the_appliance_holds_it_in_logical_pixels() {
        // 2304x1728 device pixels at scale 2 hold 1152 logical columns: the
        // window is held to that, not to 2304, which would be twice the
        // screen once winit scaled it.
        let opened = opening_size((1265, 730), (1217, 730), Some(((2304, 1728), 2.0)));
        assert_eq!(opened, (1217, 768));
        let opened = opening_size((1265, 1000), (1217, 900), Some(((2560, 1700), 2.0)));
        assert_eq!(opened, (1265, 900));
    }

    #[test]
    fn a_fractional_scale_rounds_the_desktop_down_so_the_window_fits() {
        // 1366 / 1.5 = 910.67: a window of 911 logical pixels is 1367 device
        // pixels, one more than the screen has.
        let opened = opening_size((1265, 730), (800, 600), Some(((1366, 768), 1.5)));
        assert_eq!(opened, (910, 600));
    }

    #[test]
    fn a_physical_floor_becomes_logical_rounding_up() {
        // A well's floor at scale 2 (font_size 18, window_scaling 1.5):
        // 1716x996 device pixels are 858x498 logical, and an odd count
        // rounds up so the window is not half a device pixel short.
        assert_eq!(logical_ceil((1716, 996), 2.0), (858, 498));
        assert_eq!(logical_ceil((1717, 997), 2.0), (859, 499));
        assert_eq!(logical_ceil((1001, 601), 1.0), (1001, 601));
    }

    #[test]
    fn no_monitor_leaves_the_appliance_its_own_default() {
        assert_eq!(opening_size((1265, 730), (1217, 730), None), (1265, 768));
    }

    #[test]
    fn a_window_size_becomes_a_grid_size_by_cell_division() {
        let grid = grid_size(PhysicalSize::new(800, 600), PhysicalSize::new(8, 16));
        assert_eq!(
            grid,
            GridSize {
                columns: 100,
                rows: 37
            }
        );
    }

    /// A surface that is all well, as an empty one is, holds the grid the
    /// whole window divides into.
    #[test]
    fn a_surface_with_no_bank_and_no_margin_counts_the_whole_window() {
        let surface = EmptySurface;
        assert_eq!(
            surface.grid_size(PhysicalSize::new(800, 600)),
            GridSize {
                columns: 100,
                rows: 37
            }
        );
        assert_eq!(surface.bank_minimum(), 0);
    }

    /// A degenerate cell size must not divide by zero: a renderer that
    /// has not measured its font yet reports what it has.
    #[test]
    fn a_zero_cell_size_does_not_divide_by_zero() {
        let grid = grid_size(PhysicalSize::new(800, 600), PhysicalSize::new(0, 0));
        assert_eq!(
            grid,
            GridSize {
                columns: 800,
                rows: 600
            }
        );
    }
}
