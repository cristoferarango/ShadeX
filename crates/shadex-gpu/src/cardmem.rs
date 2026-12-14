//! The card's memory as one budget for the whole layer: what the system
//! allows, what the layer aims to stay under, and what each pool may be
//! asked to give up for it.
//!
//! The system accounts a budget of the card's own memory to the process and
//! does not refuse what goes past it: it moves the excess to the PC's
//! memory, the card then reads it from there, and frames take seconds until
//! the device is removed (two release runs on a card with a budget of
//! 7.1 GB, as a Series S: 11.8 and 13.6 GB in use at the removal). Nothing
//! of the title's sizes itself by the host's card (its budgets are constants
//! by console), so the bound is the layer's to keep. `crate::hostmem` is
//! the account of what each pool holds; this module is what is done with it.
//!
//! **The figures.** The system's budget and use ([`figures`]) are asked once
//! a frame and held: every reader in a frame goes by the same figures, and
//! a copy made on a title thread costs no call into the system. The launch
//! may name a lower budget (`shadex run --card-budget`, [`ask`]): for a
//! card other programs share, and for a run on a large card that is to
//! behave as a small one.
//!
//! **The target** is the budget less a margin ([`Figures::target`]): the
//! system's budget moves by hundreds of MB while a title runs, and what no
//! pool names (the runtime's and the driver's own) grows with it. The layer
//! aims to keep the use at or under the target.
//!
//! **The classes.** A pool is of one class ([`Class`]), which says what is
//! done with it when the use nears the target, in this order:
//! - a cache is dropped (the kept mip textures, `crate::mips` `Store::trim`;
//!   free space of the layer's heaps);
//! - what can be placed in the PC's memory instead is placed there
//!   ([`may_place`], asked when a copy is made);
//! - the title's own demand is left to the title, which bounds it by its
//!   stream budget: that budget stepped down while the world ran had the
//!   title retry refused loads tens of thousands of times a frame and shed
//!   slowly, so nothing here moves it; the player can ask for coarser
//!   streamed textures (the texture detail, [`ask_texture_drop`]), and the
//!   streaming pressure ([`Pressure`]) thins far textures first while the
//!   pool refuses or the card is past its target, which the title then
//!   streams by its own level choice;
//! - the rest is required and is never refused.
//!
//! What was given up is counted in every build and said with the account's
//! line ([`line`]).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::hostmem::Pool;

/// What may be done with a pool's memory when the use nears the target
/// (module comment), in the order it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    /// Held to save work, made again from what the title or the layer still
    /// has: dropped first.
    Cache = 0,
    /// On the card for speed, with a variant in the PC's memory.
    Placeable,
    /// What the title streams, bounded by its own stream budget.
    TitleDemand,
    /// What the title's frame cannot do without.
    Required,
}

/// Every class, in [`Class`]'s order, with its name in the line.
pub(crate) const CLASSES: [(Class, &str); 4] = [
    (Class::Cache, "cache"),
    (Class::Placeable, "placeable"),
    (Class::TitleDemand, "the title's streaming"),
    (Class::Required, "required"),
];

/// The class of `pool`'s memory on the card. The streamed textures are two
/// classes in one pool: the kept ones are a cache, counted apart by the
/// caller (`crate::mips::kept_bytes`).
pub(crate) fn class(pool: Pool) -> Class {
    match pool {
        Pool::Streamed | Pool::Geometry => Class::TitleDemand,
        Pool::Copies | Pool::Bind => Class::Placeable,
        Pool::Textures
        | Pool::FedHeap
        | Pool::RayTracing
        | Pool::FrameGen
        | Pool::Sharpen
        | Pool::Upload
        | Pool::ReadBack
        | Pool::Diagnostics
        | Pool::AliasPool => Class::Required,
    }
}

/// The budget the launch asked for, in bytes; 0: the system's.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The launch names a budget of the card's memory (`shadex run
/// --card-budget`), in bytes: it takes the place of the system's where it
/// is lower. Call before the title runs.
pub fn ask(budget: Option<u64>) {
    ASKED.store(budget.unwrap_or(0), Relaxed);
    if let Some(b) = budget {
        tracing::info!("card memory: budget {} MB (--card-budget); the lower of it and the system's holds", b >> 20);
    }
}

/// The card's memory as the layer goes by it, in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Figures {
    /// The budget: the system's, or the launch's where that is lower.
    pub(crate) budget: u64,
    /// The system's own budget.
    pub(crate) system: u64,
    /// The card's own memory in use, by the system's count.
    pub(crate) used: u64,
}

impl Figures {
    /// What the layer aims to stay under: the budget less a margin, at
    /// least [`MARGIN_LEAST`]. On 8 GB-class budgets (&lt; 9 GiB) the margin is
    /// a sixteenth so Series X 4K + FG keeps headroom instead of spilling.
    pub(crate) fn target(&self) -> u64 {
        let part = if self.budget < (9 << 30) { self.budget / 16 } else { self.budget / 32 };
        self.budget.saturating_sub(part.max(MARGIN_LEAST))
    }

    /// The free space the streamed textures' heaps are held at while the
    /// use is near the target (`crate::mips` `Store::trim`): what the
    /// textures of the next frames take with no heap made. A sixteenth of
    /// the budget, between [`RESERVE_LEAST`] and [`RESERVE_MOST`], while
    /// the use is at or under the target. Past the target the reserve is
    /// [`RESERVE_LEAST`]: the full slack would ask the stream to give up
    /// more while the card is already past its aim.
    pub(crate) fn reserve(&self) -> u64 {
        if self.used > self.target() {
            RESERVE_LEAST
        } else {
            (self.budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST)
        }
    }

    /// The use past which the system starts moving the layer's memory to
    /// the PC's memory, on the way to removing the device: the budget less
    /// a thirty-second of it, between [`WALL_LEAST`] and [`WALL_MOST`].
    ///
    /// The target is the aim; this is the cliff. One run at a target of
    /// 10.1 GB of a budget of 10.8 sat between 10.1 and 10.7 GB and took
    /// frames of 926 and 578 ms at the top of that range, recovering each
    /// time: the system paged what went past the budget and the pager then
    /// had to bring it back. Whatever room the layer keeps, it is this
    /// reserve that keeps it off that.
    pub(crate) fn wall(&self) -> u64 {
        self.budget.saturating_sub((self.budget / 32).clamp(WALL_LEAST, WALL_MOST))
    }
}

/// The least margin between the budget and the target. (A sixteenth of the
/// budget, at least 256 MB, held a 6 GB card at 4.7-4.8 GB of a budget of
/// 5226 MB that never moved, with streamed textures thinned for want of
/// room.)
const MARGIN_LEAST: u64 = 160 << 20;
/// The bounds of [`Figures::wall`]: the room kept under the system's budget
/// whatever the budget is.
const WALL_LEAST: u64 = 256 << 20;
const WALL_MOST: u64 = 640 << 20;
/// The bounds of [`Figures::reserve`].
const RESERVE_LEAST: u64 = 256 << 20;
const RESERVE_MOST: u64 = 1 << 30;

/// Free bytes of the streamed textures' heaps above [`RESERVE_LEAST`] while
/// the use is past the target on a tight budget. An empty heap may be given
/// back for that many bytes (`crate::texheap::release_empty`). Otherwise
/// nothing is given back: under the target, or on a card with room, the
/// spare heap stays for the next stream.
pub(crate) fn streaming_excess(free: u64, over_target: bool, tight: bool) -> u64 {
    if over_target && tight { free.saturating_sub(RESERVE_LEAST) } else { 0 }
}

/// How long figures are held when no frame begins (a load).
const HELD: Duration = Duration::from_millis(50);

/// The last look at the system: the frame and the time of it, what it
/// gave, and the bytes of the streamed textures' heaps then.
struct Look {
    frame: u64,
    at: Option<Instant>,
    figures: Option<Figures>,
    heaps: u64,
}

static LOOK: Mutex<Look> = Mutex::new(Look { frame: 0, at: None, figures: None, heaps: 0 });

/// The figures of this frame and the streamed textures' heaps' bytes at the
/// look that gave them; the system is asked at the first call of a frame
/// (and after [`HELD`] where none begins). `None`: the system reports none,
/// or no host is made yet (the frame line's telemetry asks too, and must
/// not make one).
fn look() -> (Option<Figures>, u64) {
    // Before the look is kept: a later caller with a host gets its own.
    let Some(host) = crate::host::host_if_initialized() else {
        return (None, 0);
    };
    let frame = crate::frame::current();
    let mut l = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at.is_some_and(|at| l.frame == frame && at.elapsed() < HELD) {
        return (l.figures, l.heaps);
    }
    let asked = ASKED.load(Relaxed);
    l.figures = host.video_memory().map(|[system, used, ..]| Figures {
        budget: if asked == 0 { system } else { system.min(asked) },
        system,
        used,
    });
    l.heaps = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps);
    PLACED_SINCE.store(0, Relaxed);
    (l.frame, l.at) = (frame, Some(Instant::now()));
    add(LOOKS, 1);
    if l.figures.is_some_and(|f| f.used > f.target()) {
        add(LOOKS_OVER, 1);
    }
    (l.figures, l.heaps)
}

/// The card's memory as the layer goes by it this frame; `None`: the
/// system reports no figures.
pub(crate) fn figures() -> Option<Figures> {
    look().0
}

/// Last available sample for logging. Calling look here could refresh the
/// budget and reset the allocation counters just to produce a report.
pub(crate) fn last_figures() -> Option<Figures> {
    LOOK.try_lock().ok()?.figures
}

/// The texture detail the player asked for (`shadex_game` `settings.rs`
/// `Target::TextureDetail`): how many levels below the title's choice every
/// streamed texture is asked for, 0 to 2. The title's own band choice is
/// replaced whole by one that takes this many bands off its answer
/// (`apps/shadex` `hooks.rs` `stream_band`); the title then drops the
/// levels through its own jobs and sets its own views. Textures loaded
/// whole with their resource have no bands and keep every level.
static TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

/// Whether the title's band choice is the layer's (`stream_band` placed).
static TEXTURE_DROP_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player's texture detail: `levels` below the title's choice.
pub fn ask_texture_drop(levels: u32) {
    let levels = levels.min(MOST_TEXTURE_DROP);
    if TEXTURE_DROP.swap(u64::from(levels), Relaxed) != u64::from(levels) {
        tracing::info!("card memory: streamed textures {levels} levels below the title's choice");
    }
}

/// The most levels [`ask_texture_drop`] takes: the bands are four, and the
/// coarsest stays.
const MOST_TEXTURE_DROP: u32 = 2;

/// The levels below the title's choice; read at every band the title
/// chooses.
pub fn texture_drop() -> u32 {
    TEXTURE_DROP.load(Relaxed) as u32
}

/// The levels below the title's choice for a texture the title put in
/// `band` (0 the coarsest, 3 the finest and nearest): the player's texture
/// detail, or the streaming pressure's where that asks for more
/// ([`Pressure`]). Called at every band the title chooses; the pressure is
/// stepped by the frame ([`pressure_tick`]), not here: the title chooses
/// bands only when it looks at a texture again, which may be seldom.
pub fn band_drop(band: u32) -> u32 {
    BAND_CALLS.fetch_add(1, Relaxed);
    texture_drop().max(adaptive_drop(PRESSURE_LEVEL.load(Relaxed) as u32, band))
}

/// Bands chosen since the start, for the pressure's periodic line.
static BAND_CALLS: AtomicU64 = AtomicU64::new(0);

/// The levels the streaming pressure `level` takes off a texture in `band`:
/// the farthest bands first, the nearest last, so what is in front of the
/// camera keeps its detail longest.
///
/// | level | bands 0-1 (far) | band 2 | band 3 (near) |
/// |-------|-----------------|--------|---------------|
/// | 0     | 0               | 0      | 0             |
/// | 1     | 1               | 0      | 0             |
/// | 2     | 1               | 1      | 0             |
/// | 3     | 2               | 1      | 1             |
/// | 4     | 2               | 2      | 2             |
pub(crate) fn adaptive_drop(level: u32, band: u32) -> u32 {
    let far = band <= 1;
    match level {
        0 => 0,
        1 => u32::from(far),
        2 => u32::from(band <= 2),
        3 => 1 + u32::from(far),
        _ => MOST_TEXTURE_DROP,
    }
}

/// The streaming pressure: how far the streamed textures are thinned below
/// the title's choice, by distance ([`adaptive_drop`]), so the title's
/// streamed pool and the card hold what is near and needed now.
///
/// The title's streaming is sized for a console's memory. On a small card
/// its pool fills, and the title then retries the loads refused at the
/// pool's budget without end: tens of millions of refusals a minute, each
/// under its pager's lock, the CPU spent on them and the refused models
/// (roads, faces) and their lighting left out (#3080). Thinning far textures
/// gives that room back to what is near, which the title then streams by its
/// own jobs; its own priorities and prefetch by motion stay its own.
///
/// Stepped once a frame: up one level after [`RAISE_FRAMES`] frames in a row
/// with refusals at the pool's budget or the card's use past its target;
/// down one after a calm of [`LOWER_FRAMES`] frames (no refusals, the pool
/// under nine tenths of its budget, the card under its target), the calm
/// asked for doubling each time a lowering is undone soon after
/// ([`BOUNCE_FRAMES`]), up to [`MOST_BOUNCES`] doublings. A card with room
/// stays at level 0: nothing changes there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pressure {
    pub(crate) level: u32,
    /// Frames in a row under pressure, and calm.
    hot: u32,
    calm: u32,
    /// Lowerings undone soon after, which lengthen the calm asked for.
    bounces: u32,
    /// Frames since the last lowering (saturating).
    since_lower: u32,
}

/// One frame's figures for [`Pressure::step`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sample {
    /// Hand-outs refused at the pool's budget or for room since the last step.
    pub(crate) refused: u64,
    /// The pool's use in thousandths of its budget.
    pub(crate) pool_milli: u64,
    /// The card's use is past the layer's target.
    pub(crate) card_over: bool,
}

pub(crate) const MOST_PRESSURE: u32 = 4;
/// The most the card past its target raises the pressure to (far and middle
/// bands thinned, the nearest whole).
const CARD_OVER_MOST: u32 = 2;
// Raise faster under refusals: 8 frames left Series X 4K on 8 GB thrashing
// the pager (millions of retries) before far mips thinned. 4 ≈ 130 ms @30.
const RAISE_FRAMES: u32 = 4;
const LOWER_FRAMES: u32 = 450;
const BOUNCE_FRAMES: u32 = 300;
const MOST_BOUNCES: u32 = 3;

impl Default for Pressure {
    fn default() -> Self {
        Self::NEW
    }
}

impl Pressure {
    /// At level 0, with no lowering behind it.
    const NEW: Pressure = Pressure { level: 0, hot: 0, calm: 0, bounces: 0, since_lower: u32::MAX };

    /// Steps by one frame's figures; the new level if it changed.
    pub(crate) fn step(&mut self, s: Sample) -> Option<u32> {
        self.since_lower = self.since_lower.saturating_add(1);
        // The card past its target raises only to CARD_OVER_MOST and holds
        // there: much of its use is no streamed texture's (the runtime's,
        // the title's targets and geometry), and thinning the near ones for
        // it would leave them blurred for good. Refusals raise to the top.
        let card_pressed = s.card_over && self.level < CARD_OVER_MOST;
        let pressed = s.refused > 0 || card_pressed;
        if pressed {
            self.calm = 0;
            self.hot += 1;
            if self.hot >= RAISE_FRAMES && self.level < MOST_PRESSURE {
                self.hot = 0;
                if self.since_lower <= BOUNCE_FRAMES {
                    self.bounces = (self.bounces + 1).min(MOST_BOUNCES);
                }
                self.level += 1;
                return Some(self.level);
            }
            return None;
        }
        self.hot = 0;
        if s.pool_milli >= 900 || (s.card_over && self.level <= CARD_OVER_MOST) {
            // Full but taking what it asks: hold.
            self.calm = 0;
            return None;
        }
        self.calm += 1;
        if self.level > 0 && self.calm >= LOWER_FRAMES << self.bounces {
            self.calm = 0;
            self.level -= 1;
            self.since_lower = 0;
            if self.level == 0 {
                self.bounces = self.bounces.saturating_sub(1);
            }
            return Some(self.level);
        }
        None
    }
}

/// [`Pressure::level`], read at every band.
static PRESSURE_LEVEL: AtomicU64 = AtomicU64::new(0);
/// The frame the pressure was last stepped in.
static PRESSURE_FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
/// The pressure and the refusal count at its last step.
static PRESSURE: Mutex<(Pressure, u64)> = Mutex::new((Pressure::NEW, 0));

/// Steps the pressure once for the title's frame `frame`; called as the
/// frame begins (`crate::frame`). A second call for the same frame does
/// nothing.
pub(crate) fn pressure_tick(frame: u64) {
    let last = PRESSURE_FRAME.load(Relaxed);
    if last == frame || PRESSURE_FRAME.compare_exchange(last, frame, Relaxed, Relaxed).is_err() {
        return;
    }
    let Some((refused_total, used, budget)) = crate::pager::pressure_sample() else { return };
    let Ok(mut g) = PRESSURE.try_lock() else { return };
    let (p, seen) = &mut *g;
    let refused = refused_total.saturating_sub(*seen);
    *seen = refused_total;
    let card_over = figures().is_some_and(|f| f.used > f.target());
    let pool_milli = if budget == 0 { 0 } else { (u128::from(used) * 1000 / u128::from(budget)) as u64 };
    // The order the module comment gives, enforced every frame instead of
    // only where a pool is about to refuse an object: past the target the
    // caches go first (the kept mip textures, the staging arenas' idle
    // space, an idle card spare), so the room a title's next allocation
    // needs is there before it asks. A trim under its limit drops nothing.
    if card_over {
        reclaim_if_leaning();
    }
    // The wall: the system's own budget less a reserve (the cliff named at
    // [`Figures::wall`]). Past it the system pages the card's memory and
    // frames take hundreds of milliseconds; said once, with what the
    // figures were, so a run's log names the moment the layer got there.
    if let Some(f) = figures()
        && f.used > f.wall()
    {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                used_mb = f.used >> 20,
                budget_mb = f.budget >> 20,
                wall_mb = f.wall() >> 20,
                target_mb = f.target() >> 20,
                "card memory: the use is past the wall under the system's budget (said once), where the system starts \
                 moving the layer's memory to the PC's memory and frames can take hundreds of milliseconds; what is a \
                 cache is dropped every frame from here until the use is under the target again"
            );
        }
    }
    if frame % 600 == 0 {
        tracing::debug!(
            level = p.level,
            pool_mb = used >> 20,
            budget_mb = budget >> 20,
            refused,
            card_over,
            bands = BAND_CALLS.load(Relaxed),
            "streaming pressure"
        );
    }
    if let Some(level) = p.step(Sample { refused, pool_milli, card_over }) {
        PRESSURE_LEVEL.store(u64::from(level), Relaxed);
        tracing::info!(
            level,
            pool_mb = used >> 20,
            budget_mb = budget >> 20,
            refused,
            card_over,
            "streaming pressure: far streamed textures thinned to level {level} of {MOST_PRESSURE} (0: as the title \
             chooses); the nearest keep their detail longest"
        );
    }
}

/// The streaming pressure's level now, for the menu and the panel.
pub fn pressure_level() -> u32 {
    PRESSURE_LEVEL.load(Relaxed) as u32
}

/// The title's band choice is the layer's: [`ask_texture_drop`] reaches it.
pub fn texture_drop_placed() {
    TEXTURE_DROP_PLACED.store(true, Relaxed);
}

/// The texture detail's line for the menu: empty when it takes effect.
pub fn texture_drop_status() -> String {
    if TEXTURE_DROP_PLACED.load(Relaxed) {
        String::new()
    } else {
        shadex_core::i18n::text("status.texture_drop_inactive").to_owned()
    }
}

/// Whether the streamed textures' heaps may grow by `bytes`: the use, with
/// what those heaps grew by since the frame's look, stays at or under the
/// target. On a tight budget (8–12 GB) leave 256 MiB under the target for
/// Series X 4K RTs + FG. With no figures, they may.
pub(crate) fn may_grow(bytes: u64) -> bool {
    let (Some(f), at_look) = look() else { return true };
    let grown = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    let room = if tight_budget() { f.target().saturating_sub(256 << 20) } else { f.target() };
    f.used + grown + bytes <= room
}

/// Whether a copy of title memory of `bytes` may be made in the card's
/// memory instead of the PC's (`crate::shadow`): with it the use stays
/// under [`placement_cap`]. Copies are made as the world loads, before its
/// textures and targets are on the card: the fifth is theirs. With no
/// figures, it may. What was allowed since the frame's look is counted with
/// the use: a load makes many copies between two looks.
pub(crate) fn may_place(bytes: u64) -> bool {
    let Some(f) = figures() else { return true };
    let may = f.used + PLACED_SINCE.load(Relaxed) + bytes <= placement_cap(f.budget, upscaler_on());
    if may {
        PLACED_SINCE.fetch_add(bytes, Relaxed);
    }
    may
}

/// What the copies leave on a card under [`SHARE_UNDER`] for frame
/// generation (and its input copies / NGX), past four fifths of the budget.
/// Port of Vodka/Larp: without this, 8 GB cards fill during FG and spill.
const UPSCALER_ROOM: u64 = 512 << 20;

/// Four fifths of the budget, less [`UPSCALER_ROOM`] when FG is on and the
/// budget is under [`SHARE_UNDER`]. Past the budget the system pages and the
/// device is removed — so on 8 GB Series X 4K the room is reserved first.
fn placement_cap(budget: u64, upscaler: bool) -> u64 {
    let cap = budget / 10 * 8;
    if upscaler && budget < SHARE_UNDER {
        cap.saturating_sub(UPSCALER_ROOM)
    } else {
        cap
    }
}

/// Frame generation is on and takes unnamed card memory (Vodka: RR or
/// `generated_each`; ShadeX has no RR yet — Streamline only when generating).
fn upscaler_on() -> bool {
    crate::dlssfg::generated_each() > 0 || crate::slfg::frame_generation_active()
}

/// Whether the card's DXGI budget is under [`SHARE_UNDER`] (8–12 GB class),
/// independent of `SHADEX_ALIAS_SHARE`. Used for compact heaps / early trim.
pub(crate) fn tight_budget() -> bool {
    static TIGHT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    match TIGHT.get() {
        Some(&tight) => tight,
        None => figures().is_some_and(|f| *TIGHT.get_or_init(|| f.budget < SHARE_UNDER)),
    }
}

/// Asks everything that holds card memory nothing names any more to give it
/// back, in the order of the classes: the kept mip textures (a cache), the
/// upload staging arenas of the feed and of the host copies, and an idle Card
/// buffer-heap spare. Called where the card is at its target and a pool is
/// about to refuse an object, so a title that is merely tight keeps its
/// objects on the card instead of being served from title memory.
pub(crate) fn reclaim() {
    let started = std::time::Instant::now();
    crate::mips::reclaim();
    let finished = crate::host::finished();
    let now = crate::host::now_ms();
    crate::shadow::trim_uploads(finished, now);
    crate::heapfeed::trim_uploads(finished, now);
    crate::heaps::trim_idle_card_spare();
    RECLAIMS.fetch_add(1, Relaxed);
    RECLAIM_US.fetch_add(started.elapsed().as_micros() as u64, Relaxed);
}

/// The sweeps of [`reclaim`] so far, and the microseconds they took: what a
/// long frame is charged for when the card is at its target
/// ([`crate::hitch`]).
static RECLAIMS: AtomicU64 = AtomicU64::new(0);
static RECLAIM_US: AtomicU64 = AtomicU64::new(0);

/// The sweeps of [`reclaim`] so far.
pub(crate) fn reclaims() -> u64 {
    RECLAIMS.load(Relaxed)
}

/// The microseconds spent in [`reclaim`] so far.
pub(crate) fn reclaim_us() -> u64 {
    RECLAIM_US.load(Relaxed)
}

/// [`reclaim`] while the card's use stands at its target, at most every
/// [`RECLAIM_MS`]: what the callers that are about to ask for memory call,
/// so the ask does not pay for the sweep when there is room. A trim under the
/// limit drops nothing, so the sweep is cheap when the pools are already lean.
pub(crate) fn reclaim_if_leaning() {
    const RECLAIM_MS: u64 = 16;
    let Some(f) = figures() else { return };
    if f.used < f.target() {
        return;
    }
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    let last = LAST.load(Relaxed);
    if now < last.saturating_add(RECLAIM_MS)
        || LAST.compare_exchange(last, now, Relaxed, Relaxed).is_err()
    {
        return;
    }
    reclaim();
}

/// Whether the host copies of the title's alias pool share memory as the
/// title's resources share pages (`crate::poolheap`): on a card whose
/// budget is under [`SHARE_UNDER`]. Sharing saves memory and nothing else,
/// so a card with room keeps a host copy of its own for each resource.
/// `SHADEX_ALIAS_SHARE=1` or `0` (also `true`/`on`/`yes` or `false`/`off`/`no`)
/// says it for the run, whatever the card.
pub(crate) fn share_pool() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> =
        std::sync::LazyLock::new(|| parse_alias_share_override(std::env::var_os("SHADEX_ALIAS_SHARE").as_deref()));
    // By the first figures there are, and then for the run: the budget
    // moves while the title runs, and a pool laid out is not taken apart.
    static BY_BUDGET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.unwrap_or_else(|| match BY_BUDGET.get() {
        Some(&share) => share,
        None => figures().is_some_and(|f| *BY_BUDGET.get_or_init(|| f.budget < SHARE_UNDER)),
    })
}

/// Whether the small host copies are packed into heaps they share
/// (`crate::copyheaps`): on Windows ([`packs_on`]) when the budget is under
/// [`SHARE_UNDER`]. AMD pads each committed buffer to ≥256 KiB (largest
/// measured win); NVIDIA still wastes 64 KiB alignment on many tiny copies,
/// which matters for Series X 4K on 12 GB. Packing saves memory and nothing
/// else. `SHADEX_PACK_COPIES=1` or `0` says it for the run, whatever the card.
pub(crate) fn pack_copies() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> =
        std::sync::LazyLock::new(|| match std::env::var("SHADEX_PACK_COPIES").as_deref() {
            Ok("1") => Some(true),
            Ok("0") => Some(false),
            _ => None,
        });
    // By the first figures there are, and then for the run, as
    // [`share_pool`].
    static BY_CARD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.unwrap_or_else(|| match BY_CARD.get() {
        Some(&pack) => pack,
        None => figures().is_some_and(|f| {
            *BY_CARD.get_or_init(|| packs_on(crate::host::on_wine(), f.budget))
        }),
    })
}

/// [`pack_copies`]' rule by the card: budget under [`SHARE_UNDER`], on
/// Windows' own driver. Under Wine the calls go to vkd3d-proton, whose small
/// committed buffers were not measured, so there each copy stays committed
/// (`SHADEX_PACK_COPIES=1` still packs them).
fn packs_on(wine: bool, budget: u64) -> bool {
    !wine && budget < SHARE_UNDER
}

/// Parses `SHADEX_ALIAS_SHARE` using the shared switch words (case-insensitive,
/// surrounding whitespace ignored). Blank or unrecognised values return `None`
/// so the automatic `< SHARE_UNDER` budget rule applies.
fn parse_alias_share_override(value: Option<&std::ffi::OsStr>) -> Option<bool> {
    match shadex_core::switch::word_in("SHADEX_ALIAS_SHARE", value, &["1", "true", "on", "yes", "0", "false", "off", "no"]) {
        Some("1" | "true" | "on" | "yes") => Some(true),
        Some("0" | "false" | "off" | "no") => Some(false),
        _ => None,
    }
}

/// The budget under which the alias pool's host copies share memory
/// ([`share_pool`]).
///
/// Was 10 GiB: 12 GB cards (DXGI budget ~10.4–11.5 GiB) skipped sharing and
/// Series X at 4K spilled ~1.4 GiB past the budget → ~16 FPS. Raising to 13 GiB
/// turns sharing on for those cards (~1–1.5 GiB saved; measured with
/// `SHADEX_ALIAS_SHARE=1` on 12 GB Series X with no picture change). Cards with
/// more room still keep a host copy each. Override with `SHADEX_ALIAS_SHARE`.
const SHARE_UNDER: u64 = 13 << 30;

/// The bytes [`may_place`] allowed since the last look at the system.
static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

// What was given up and what went past the target, since the last line.
const LOOKS: usize = 0;
const LOOKS_OVER: usize = 1;
/// Kept textures dropped for the target, and their bytes.
pub(crate) const KEPT_DROPPED: usize = 2;
pub(crate) const KEPT_DROPPED_BYTES: usize = 3;
/// Textures placed in a heap made past the target (no room in the heaps
/// there were), and textures larger than a heap, given one of their own.
pub(crate) const PAST_TARGET: usize = 4;
pub(crate) const OWN_HEAP: usize = 5;
/// Streamed textures placed; those of them placed on 4 KiB, and the bytes
/// that took less than the default alignment would have
/// (`crate::texheap`).
pub(crate) const PLACED: usize = 6;
pub(crate) const PLACED_SMALL: usize = 7;
pub(crate) const PLACED_SMALL_SAVED: usize = 8;
const COUNTS: usize = 9;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Counts `n` of `what` (one of the constants above).
pub(crate) fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
}

/// The budget's part of the account's line (`crate::hostmem` `line`), with
/// `kept` bytes of kept textures and the account `a`; the counts are since
/// the last call.
pub(crate) fn line(a: &crate::hostmem::Account, kept: u64) -> String {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else {
        return "; the card's budget: the system reports no figures, so nothing is bounded".to_owned();
    };
    let mut by = [0u64; CLASSES.len()];
    for (pool, bytes) in a.largest(crate::hostmem::Place::Card) {
        by[class(pool) as usize] += bytes;
    }
    // The kept textures are the streamed pool's cache; the heaps' free
    // space is nobody's.
    let kept = kept.min(by[Class::TitleDemand as usize]);
    by[Class::TitleDemand as usize] -= kept;
    by[Class::Cache as usize] += kept + a.free[crate::hostmem::Place::Card as usize];
    let named: u64 = by.iter().sum();
    by[Class::Required as usize] += f.used.saturating_sub(named);
    let classes = CLASSES.iter().map(|&(class, name)| format!("{name} {}", mb(by[class as usize]))).collect::<Vec<_>>().join(", ");
    let heaps = crate::texheap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        format!(
            "; the streamed textures' heaps: {blocks} of {} MB, {} MB in heaps of one texture",
            mb(crate::texheap::block()),
            mb(all.saturating_sub(pooled))
        )
    });
    format!(
        "; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB, {} MB less than at 64 KiB",
        mb(f.target()),
        mb(f.budget),
        if f.budget < f.system { " (--card-budget)" } else { "" },
        if f.used > f.target() { "over" } else { "under" },
        mb(f.used.abs_diff(f.target())),
        c[LOOKS_OVER],
        c[LOOKS],
        c[KEPT_DROPPED],
        mb(c[KEPT_DROPPED_BYTES]),
        c[PAST_TARGET],
        c[OWN_HEAP],
        c[PLACED],
        c[PLACED_SMALL],
        mb(c[PLACED_SMALL_SAVED]),
    )
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn copies_are_packed_when_the_budget_is_short() {
        let gb = |n: u64| n << 30;
        // 8 GB and 12 GB class budgets (DXGI ~6.5–11.5 GiB): packed on Windows.
        assert!(packs_on(false, gb(6) + (512 << 20)));
        assert!(packs_on(false, gb(10) - 1));
        assert!(packs_on(false, gb(11)));
        assert!(packs_on(false, SHARE_UNDER - 1));
        // At/above SHARE_UNDER: committed copies as before.
        assert!(!packs_on(false, SHARE_UNDER));
        assert!(!packs_on(false, gb(15)));
        assert!(!packs_on(false, gb(23)));
    }

    #[test]
    fn share_under_covers_twelve_gib_card_budgets() {
        // DXGI local budget on a 12 GB card is typically ~10.4–11.5 GiB, not the
        // sticker size. Old SHARE_UNDER (10 GiB) skipped alias sharing there and
        // Series X 4K spilled VRAM; 13 GiB turns sharing on for that class
        // (sticker 12 GiB is also under the threshold).
        assert!(11 << 30 < SHARE_UNDER);
        assert!(10 << 30 < SHARE_UNDER);
        assert!((12 << 30) < SHARE_UNDER);
        assert_eq!(SHARE_UNDER, 13 << 30);
    }

    #[test]
    fn copies_are_not_packed_by_default_under_wine() {
        let gb = |n: u64| n << 30;
        // Under vkd3d-proton packing was not measured: stay committed unless
        // SHADEX_PACK_COPIES=1.
        assert!(!packs_on(true, gb(6) + (512 << 20)));
        assert!(!packs_on(true, gb(10) - 1));
        assert!(!packs_on(true, gb(11)));
    }

    #[test]
    fn alias_share_override_accepts_switch_words_and_whitespace() {
        for on in ["1", "true", "TRUE", "on", " yes ", " 1 "] {
            assert_eq!(parse_alias_share_override(Some(OsStr::new(on))), Some(true), "{on:?}");
        }
        for off in ["0", "false", "FALSE", "off", " no ", " 0 "] {
            assert_eq!(parse_alias_share_override(Some(OsStr::new(off))), Some(false), "{off:?}");
        }
        for auto in [None, Some(""), Some("   "), Some("auto"), Some("maybe")] {
            assert_eq!(parse_alias_share_override(auto.map(OsStr::new)), None, "{auto:?}");
        }
    }

    const PRESSED: Sample = Sample { refused: 1000, pool_milli: 1000, card_over: false };
    const CALM: Sample = Sample { refused: 0, pool_milli: 700, card_over: false };

    fn run(p: &mut Pressure, s: Sample, frames: u32) -> Vec<u32> {
        (0..frames).filter_map(|_| p.step(s)).collect()
    }

    #[test]
    fn far_bands_are_thinned_first_and_the_nearest_last() {
        for level in 0..=MOST_PRESSURE {
            for band in 0..3 {
                assert!(adaptive_drop(level, band) >= adaptive_drop(level, band + 1), "level {level} band {band}");
            }
            if level < MOST_PRESSURE {
                for band in 0..=3 {
                    assert!(adaptive_drop(level, band) <= adaptive_drop(level + 1, band));
                }
            }
        }
        assert_eq!((0..=3).map(|b| adaptive_drop(0, b)).collect::<Vec<_>>(), [0, 0, 0, 0]);
        assert_eq!((0..=3).map(|b| adaptive_drop(1, b)).collect::<Vec<_>>(), [1, 1, 0, 0]);
        assert_eq!((0..=3).map(|b| adaptive_drop(MOST_PRESSURE, b)).collect::<Vec<_>>(), [2, 2, 2, 2]);
    }

    #[test]
    fn a_card_with_room_is_never_thinned() {
        let mut p = Pressure::default();
        assert!(run(&mut p, CALM, 10_000).is_empty());
        assert!(run(&mut p, Sample { refused: 0, pool_milli: 950, card_over: false }, 10_000).is_empty());
        assert_eq!(p.level, 0);
    }

    #[test]
    fn refusals_raise_fast_and_calm_lowers_slowly() {
        let mut p = Pressure::default();
        assert_eq!(run(&mut p, PRESSED, RAISE_FRAMES * MOST_PRESSURE), [1, 2, 3, 4]);
        // Held at the most.
        assert!(run(&mut p, PRESSED, 1000).is_empty());
        // A full pool that takes what it asks for holds the level.
        assert!(run(&mut p, Sample { refused: 0, pool_milli: 990, card_over: false }, 10_000).is_empty());
        assert_eq!(run(&mut p, CALM, LOWER_FRAMES - 1), Vec::<u32>::new());
        assert_eq!(run(&mut p, CALM, 1), [3]);
        // The card past its target presses as refusals do.
        let mut q = Pressure::default();
        assert_eq!(run(&mut q, Sample { refused: 0, pool_milli: 500, card_over: true }, RAISE_FRAMES), [1]);
    }

    #[test]
    fn a_small_cards_target_leaves_headroom_for_series_x_4k() {
        let f = |budget: u64| Figures { budget, system: budget, used: 0 };
        // 8 GB class (&lt; 9 GiB): sixteenth margin for 4K + FG headroom.
        assert_eq!(f(5226 << 20).target() >> 20, 5226 - 5226 / 16 - 1);
        // Still at least MARGIN_LEAST on a tiny budget.
        assert_eq!(f(2048 << 20).target(), (2048 - 160) << 20);
        // Large cards (≥ 9 GiB): thirty-second as before.
        assert_eq!(f(16 << 30).target(), (16 << 30) - (512 << 20));
        assert_eq!(f(10 << 30).target(), (10 << 30) - ((10 << 30) / 32));
    }

    #[test]
    fn reserve_drops_to_the_least_when_use_is_past_the_target() {
        let budget = 16 << 30;
        let under = Figures { budget, system: budget, used: 0 };
        assert_eq!(under.reserve(), RESERVE_MOST);
        let at = Figures { budget, system: budget, used: under.target() };
        assert_eq!(at.reserve(), RESERVE_MOST);
        let over = Figures { budget, system: budget, used: under.target() + 1 };
        assert_eq!(over.reserve(), RESERVE_LEAST);
        // Under the target a mid-size card keeps a sixteenth, inside the clamp.
        let mid = Figures { budget: 8 << 30, system: 8 << 30, used: 0 };
        assert_eq!(mid.reserve(), (8 << 30) / 16);
    }

    #[test]
    fn streaming_excess_is_only_free_heap_above_the_least_reserve_when_tight_and_over() {
        assert_eq!(streaming_excess(0, true, true), 0);
        assert_eq!(streaming_excess(RESERVE_LEAST, true, true), 0);
        assert_eq!(streaming_excess(RESERVE_LEAST + (32 << 20), true, true), 32 << 20);
        assert_eq!(streaming_excess((400 << 20), true, true), (400 << 20) - RESERVE_LEAST);
        // A card with room, or one still under its target, keeps the spare heap.
        assert_eq!(streaming_excess(RESERVE_LEAST + (32 << 20), true, false), 0);
        assert_eq!(streaming_excess(RESERVE_LEAST + (32 << 20), false, true), 0);
    }

    #[test]
    fn placement_cap_reserves_upscaler_room_on_tight_cards() {
        let gb = |n: u64| n << 30;
        // No FG: four fifths.
        assert_eq!(placement_cap(gb(8), false), gb(8) / 10 * 8);
        // FG on 8 GB: four fifths less 512 MiB (Vodka UPSCALER_ROOM).
        assert_eq!(placement_cap(gb(8), true), gb(8) / 10 * 8 - UPSCALER_ROOM);
        // Large card with FG: no extra reserve (share/pack off path).
        assert_eq!(placement_cap(gb(16), true), gb(16) / 10 * 8);
    }

    #[test]
    fn the_card_past_its_target_thins_far_bands_only_and_holds() {
        const OVER: Sample = Sample { refused: 0, pool_milli: 500, card_over: true };
        let mut p = Pressure::default();
        // Raised to the card's most and held there, however long.
        assert_eq!(run(&mut p, OVER, 100_000), (1..=CARD_OVER_MOST).collect::<Vec<_>>());
        // Refusals raise past it; the card past its target alone then
        // lowers back to its most, not below.
        let hot = Sample { refused: 5, pool_milli: 1000, card_over: true };
        assert_eq!(run(&mut p, hot, RAISE_FRAMES * 2), [3, 4]);
        let levels = run(&mut p, OVER, 1_000_000);
        assert_eq!(levels.last(), Some(&CARD_OVER_MOST));
        assert!(levels.iter().all(|&l| l >= CARD_OVER_MOST));
    }

    #[test]
    fn a_lowering_undone_soon_after_asks_for_a_longer_calm() {
        let mut p = Pressure::default();
        run(&mut p, PRESSED, RAISE_FRAMES * 2);
        assert_eq!(p.level, 2);
        assert_eq!(run(&mut p, CALM, LOWER_FRAMES), [1]);
        // Pressed again at once: a bounce.
        assert_eq!(run(&mut p, PRESSED, RAISE_FRAMES), [2]);
        assert_eq!(p.bounces, 1);
        assert!(run(&mut p, CALM, LOWER_FRAMES * 2 - 1).is_empty());
        assert_eq!(run(&mut p, CALM, 1), [1]);
        // Bounces are bounded.
        for _ in 0..10 {
            run(&mut p, PRESSED, RAISE_FRAMES);
            run(&mut p, CALM, LOWER_FRAMES << MOST_BOUNCES);
        }
        assert!(p.bounces <= MOST_BOUNCES);
    }
}
