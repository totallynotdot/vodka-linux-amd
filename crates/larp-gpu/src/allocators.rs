//! The host's command allocators, shared by the lists a thread records one
//! after another in a frame.
//!
//! D3D12's rules: an allocator backs any number of lists, but only one of
//! them may be recording at a time; it may be reset only once the card
//! runs no list recorded from it; a list may be reset onto any allocator of
//! its type once it is closed, its earlier submission still running or
//! not. Its memory grows with what is recorded and is reused, not given
//! back, at its reset.
//!
//! So an allocator is taken by a thread for the frame (`crate::queue`'s
//! presents) it is taken in, and every list that thread opens in that frame
//! records from it while no other list is recording from it (a second list
//! the thread has open at the same time takes a second allocator). Each
//! list opened on it holds a [`Lease`] until its recording is done with:
//! the list is opened again (its submission has finished by then), given
//! back once its flight has landed, or dropped. When the frame has moved on
//! and every lease is back, the allocator is reset and kept for the next
//! thread that needs one. The lists the card may still run hold their
//! leases, and only those: that is what keeps an allocator from being reset
//! under them, whichever thread recorded, submitted or landed them.

use std::cell::RefCell;
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;

/// The kinds of allocator: direct lists, copy queue lists, and compute queue lists.
pub(crate) const DIRECT: usize = 0;
pub(crate) const COPY: usize = 1;
pub(crate) const COMPUTE: usize = 2;
const KINDS: [D3D12_COMMAND_LIST_TYPE; 3] = [
    D3D12_COMMAND_LIST_TYPE_DIRECT,
    D3D12_COMMAND_LIST_TYPE_COPY,
    D3D12_COMMAND_LIST_TYPE_COMPUTE,
];

/// One allocator and what it is used for.
struct Pooled {
    allocator: ID3D12CommandAllocator,
    /// An exclusive native recording. Check busy allocators without
    /// acquiring their lease-state locks.
    recording: AtomicBool,
    state: Mutex<State>,
    /// When it was last put on [`FREE`] (`crate::host::now_ms`), for [`trim_idle`].
    idle_since: AtomicU64,
    /// When it was made, for the rotation in [`trim_idle`].
    born: u64,
    /// Its place in [`FREE`]: `kind` and the class it was made for ([`slot_of`]).
    slot: usize,
}

// SAFETY: D3D12 allocators may be used from any thread; every use of this
// one (a list opened on it, its reset) is claimed under `state` first, so
// two threads never use it at once.
unsafe impl Send for Pooled {}
// SAFETY: as above.
unsafe impl Sync for Pooled {}

#[derive(Default)]
struct State {
    /// Leases out: lists recorded from it since its reset whose recording
    /// is not done with.
    leases: u32,
    /// In a thread's allocators for the frame ([`Taken`]): lists may still
    /// be opened on it.
    taken: bool,
    /// The last frame a list was opened on it, for the counts.
    frame: u64,
}

impl Drop for Pooled {
    fn drop(&mut self) {
        COUNTS[ALIVE].fetch_sub(1, Relaxed);
    }
}

/// What a list holds of the allocator it was opened on, until its recording
/// is done with: dropped, it gives the allocator back.
pub(crate) struct Lease {
    pooled: Arc<Pooled>,
    /// The list is recording (opened and not closed yet).
    recording: AtomicBool,
}

impl Lease {
    /// The list was closed: the allocator may take another list.
    pub(crate) fn closed(&self) {
        if self.recording.swap(false, Relaxed) {
            self.pooled.recording.store(false, Release);
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = lock(&self.pooled);
        if *self.recording.get_mut() {
            self.pooled.recording.store(false, Release);
        }
        state.leases -= 1;
        if state.leases == 0 && !state.taken {
            drop(state);
            free(self.pooled.clone());
        }
    }
}

fn lock(pooled: &Pooled) -> std::sync::MutexGuard<'_, State> {
    pooled.state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Allocators reset, with no list recorded from them, by kind.
static FREE: Mutex<[Vec<Arc<Pooled>>; SLOTS]> =
    Mutex::new([Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()]);

/// Classes of lists ([`split_wanted`]): 0 for the title's recordings, 1 for the small
/// lists sent ahead of a submission and the copies. RADV keeps the largest command
/// stream of every command buffer, so the buffers of one allocator that once
/// recorded a big list stay big: kept apart, the small lists never land on those.
const CLASSES: usize = 2;
const SLOTS: usize = 3 * CLASSES;

/// The place of `kind` and `class` in [`FREE`] and in a thread's allocators.
const fn slot_of(kind: usize, class: usize) -> usize {
    class * 3 + kind
}

thread_local! {
    /// The class [`open_with`] takes allocators of, set by [`open_small`].
    static CLASS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `LARP_ALLOCATOR_SPLIT=1`: the small lists get allocators of their own.
fn split_wanted() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_ALLOCATOR_SPLIT").is_ok_and(|v| v.trim() == "1"))
}

/// Resets an allocator no lease and no thread holds and keeps it for reuse.
/// (Nothing else can reach it: no thread takes it, no list is on it.)
fn free(pooled: Arc<Pooled>) {
    // SAFETY: every list recorded from it since its reset gave its lease
    // back: none is recording, and none the card may still run.
    if let Err(e) = unsafe { pooled.allocator.Reset() } {
        crate::host::fail(format_args!("a command allocator did not reset ({e})"));
    }
    COUNTS[RESET].fetch_add(1, Relaxed);
    pooled.idle_since.store(crate::host::now_ms(), Relaxed);
    let slot = pooled.slot;
    FREE.lock().unwrap_or_else(|e| e.into_inner())[slot].push(pooled);
}

/// A thread's allocators for the frame, by kind.
struct Taken {
    frame: u64,
    by_slot: [Vec<Arc<Pooled>>; SLOTS],
}

/// `LARP_ALLOCATOR_TRIM=1` (off by default): [`trim_idle`] destroys command
/// allocators that have sat reset and unused. vkd3d-proton resets an allocator
/// without giving its memory back and RADV keeps the largest command stream
/// each command buffer ever grew to (80 KiB, doubling at every overflow), so
/// an allocator pool made at a peak (a load) holds that memory for good.
fn trim_wanted() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_ALLOCATOR_TRIM").is_ok_and(|v| v.trim() == "1"))
}

/// An env number (`LARP_ALLOCATOR_KEEP`, `LARP_ALLOCATOR_IDLE_MS`), or `default`.
fn trim_setting(var: &str, default: u64) -> u64 {
    std::env::var(var).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// Free allocators kept per kind whatever their age.
const TRIM_KEEP: u64 = 48;
/// Idle time before a free allocator past the kept ones is destroyed.
const TRIM_IDLE_MS: u64 = 20_000;
/// Destroyed per call at most: destroying one enters the driver.
const TRIM_MOST: usize = 8;
/// Rotation: free allocators made this long ago are all destroyed, but only
/// when at least `ROTATE_BATCH` of them are due at once (more than the eight
/// whose pools vkd3d-proton keeps for reuse, or each new allocator would take
/// back a kept pool with its big command streams and nothing would be freed).
const ROTATE_AGE_MS: u64 = 60_000;
const ROTATE_BATCH: u64 = 12;
const ROTATE_MOST: usize = 32;

/// How many free allocators, oldest first by `born`, are due for rotation: none
/// unless `batch` are, else all of them up to `most`.
fn rotate_count(born: &[u64], now: u64, age_ms: u64, batch: usize, most: usize) -> usize {
    let due = born.iter().filter(|&&b| now.saturating_sub(b) >= age_ms).count();
    if due >= batch { due.min(most) } else { 0 }
}

/// How many of the oldest of `since` (the times free allocators were put
/// back, oldest first) to destroy: those idle for `idle_ms` or more, while
/// more than `keep` remain, at most `most`.
fn trim_count(since: &[u64], now: u64, keep: usize, idle_ms: u64, most: usize) -> usize {
    let mut n = 0;
    while n < most && since.len() - n > keep && now.saturating_sub(since[n]) >= idle_ms {
        n += 1;
    }
    n
}

/// Once a second, before a submission starts (`crate::host`'s sweep): destroys
/// free allocators that have sat idle ([`trim_wanted`]). Nothing can reach one
/// on [`FREE`]: it was reset with no list recorded from it and no thread holds
/// it, so the driver gives back the command buffers it made (vkd3d-proton keeps
/// the pools of the first eight destroyed for reuse).
pub(crate) fn trim_idle() {
    if !trim_wanted() {
        return;
    }
    let now = crate::host::now_ms();
    let keep = trim_setting("LARP_ALLOCATOR_KEEP", TRIM_KEEP) as usize;
    let idle_ms = trim_setting("LARP_ALLOCATOR_IDLE_MS", TRIM_IDLE_MS);
    let (age_ms, batch) = (trim_setting("LARP_ALLOCATOR_AGE_MS", ROTATE_AGE_MS), trim_setting("LARP_ALLOCATOR_BATCH", ROTATE_BATCH) as usize);
    let mut gone: Vec<Arc<Pooled>> = Vec::new();
    {
        let mut free = FREE.lock().unwrap_or_else(|e| e.into_inner());
        for list in free.iter_mut() {
            // Put back oldest first: a taken one is the newest, from the end.
            let since: Vec<u64> = list.iter().map(|p| p.idle_since.load(Relaxed)).collect();
            let n = trim_count(&since, now, keep, idle_ms, TRIM_MOST.saturating_sub(gone.len()));
            gone.extend(list.drain(..n));
            // Then the old ones, in one burst.
            let born: Vec<u64> = list.iter().map(|p| p.born).collect();
            let mut n = rotate_count(&born, now, age_ms, batch, ROTATE_MOST);
            list.retain(|p| {
                let due = n > 0 && now.saturating_sub(p.born) >= age_ms;
                if due {
                    n -= 1;
                    gone.push(p.clone());
                }
                !due
            });
        }
    }
    if !gone.is_empty() {
        let total = TRIMMED_ALL.fetch_add(gone.len() as u64, Relaxed) + gone.len() as u64;
        COUNTS[TRIMMED].fetch_add(gone.len() as u64, Relaxed);
        // Said for the first calls and then every 64th allocator: the release build logs at info.
        if total <= 16 || total % 64 < gone.len() as u64 {
            tracing::info!(destroyed = gone.len(), total, "command allocators: idle ones destroyed (LARP_ALLOCATOR_TRIM)");
        }
    }
    // Dropped with no lock held: the host's destruction of the allocator.
    drop(gone);
}

fn drain_preserving_capacity<T>(items: &mut Vec<T>, mut consume: impl FnMut(T)) {
    for item in items.drain(..) {
        consume(item);
    }
}

#[cfg(test)]
mod tests {
    use super::{drain_preserving_capacity, rotate_count, slot_of, trim_count, SLOTS};

    #[test]
    fn every_kind_and_class_has_its_own_slot() {
        let mut seen = std::collections::HashSet::new();
        for class in 0..2 {
            for kind in 0..3 {
                assert!(slot_of(kind, class) < SLOTS);
                assert!(seen.insert(slot_of(kind, class)));
            }
        }
        assert_eq!(seen.len(), SLOTS);
        assert_eq!(slot_of(2, 0) % 3, 2);
        assert_eq!(slot_of(2, 1) % 3, 2);
    }

    #[test]
    fn rotation_waits_for_a_burst_then_takes_every_old_one() {
        let born = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 90_000, 95_000];
        assert_eq!(rotate_count(&born, 100_000, 60_000, 12, 32), 12);
        assert_eq!(rotate_count(&born, 100_000, 60_000, 13, 32), 0);
        assert_eq!(rotate_count(&born, 100_000, 60_000, 12, 5), 5);
    }

    #[test]
    fn trim_destroys_only_old_allocators_past_the_kept_ones() {
        let since = [100, 200, 300, 9_000, 9_500];
        // none idle long enough
        assert_eq!(trim_count(&since, 500, 1, 20_000, 8), 0);
        // three old enough, two kept: all three go
        assert_eq!(trim_count(&since, 25_000, 2, 20_000, 8), 3);
        // never below the kept count
        assert_eq!(trim_count(&since, 90_000, 4, 20_000, 8), 1);
        // at most `most` a call
        assert_eq!(trim_count(&since, 90_000, 0, 20_000, 2), 2);
        // nothing to trim
        assert_eq!(trim_count(&[], 90_000, 0, 20_000, 8), 0);
        assert_eq!(trim_count(&since, 90_000, 5, 20_000, 8), 0);
    }

    #[test]
    fn draining_allocators_keeps_the_per_kind_vector_allocation() {
        let mut allocators = Vec::with_capacity(8);
        allocators.extend([1, 2, 3]);
        let allocation = allocators.as_ptr();
        let capacity = allocators.capacity();
        let mut released = Vec::new();

        drain_preserving_capacity(&mut allocators, |allocator| released.push(allocator));

        assert_eq!(released, [1, 2, 3]);
        assert!(allocators.is_empty());
        assert_eq!(allocators.as_ptr(), allocation);
        assert_eq!(allocators.capacity(), capacity);
    }
}

impl Taken {
    /// The frame moved on (or the thread ends): its allocators take no
    /// more lists, and those with no lease out are reset.
    fn let_go(&mut self) {
        for slot in &mut self.by_slot {
            drain_preserving_capacity(slot, |pooled| {
                let mut state = lock(&pooled);
                state.taken = false;
                if state.leases == 0 {
                    drop(state);
                    free(pooled);
                }
            });
        }
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.let_go();
    }
}

thread_local! {
    static TAKEN: RefCell<Taken> = const { RefCell::new(Taken { frame: 0, by_slot: [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()] }) };
}

/// Opens a list on an allocator of `kind` of this thread's (`with` resets a
/// list onto it, or makes one on it): the lease it holds, and what `with`
/// gave.
fn open_with<T>(
    kind: usize,
    with: impl FnOnce(&ID3D12CommandAllocator) -> windows::core::Result<T>,
) -> windows::core::Result<(Lease, T)> {
    let frame = crate::queue::presented();
    let slot = slot_of(kind, if split_wanted() { CLASS.with(|c| c.get()) } else { 0 });
    let pooled = TAKEN
        .try_with(|taken| -> windows::core::Result<Arc<Pooled>> {
            let mut taken = taken.borrow_mut();
            if taken.frame != frame {
                taken.let_go();
                taken.frame = frame;
            }
            let found = taken.by_slot[slot].iter().rev().find(|p| claim(p, frame)).cloned();
            match found {
                Some(p) => Ok(p),
                None => {
                    let p = take(slot, true)?;
                    claim(&p, frame);
                    taken.by_slot[slot].push(p.clone());
                    Ok(p)
                }
            }
        })
        .unwrap_or_else(|_| {
            // The thread is ending: one allocator for this list alone.
            let p = take(slot, false)?;
            claim(&p, frame);
            Ok(p)
        })?;
    let lease = Lease { pooled, recording: AtomicBool::new(true) };
    COUNTS[LISTS].fetch_add(1, Relaxed);
    let made = with(&lease.pooled.allocator)?;
    Ok((lease, made))
}

/// Claims `pooled` for a list to record on, if none is recording on it.
fn claim(pooled: &Pooled, frame: u64) -> bool {
    if pooled.recording.load(Relaxed) || pooled.recording.swap(true, Acquire) {
        return false;
    }
    let mut state = lock(pooled);
    state.leases += 1;
    if state.frame != frame {
        state.frame = frame;
        COUNTS[USED].fetch_add(1, Relaxed);
    }
    true
}

/// A reset allocator of `slot` ([`slot_of`]), kept or made, taken by a thread (`taken`)
/// or by one list alone.
fn take(slot: usize, taken: bool) -> windows::core::Result<Arc<Pooled>> {
    let kind = slot % 3;
    let kept = FREE.lock().unwrap_or_else(|e| e.into_inner())[slot].pop();
    let pooled = match kept {
        Some(p) => p,
        None => {
            let Some(host) = crate::host::host() else {
                return Err(windows::core::Error::empty());
            };
            crate::made::at(if kind == COPY { "copy command allocator" } else { "command allocator" }, 0);
            // SAFETY: plain object creation.
            let allocator: ID3D12CommandAllocator = unsafe { host.device.CreateCommandAllocator(KINDS[kind]) }?;
            COUNTS[ALIVE].fetch_add(1, Relaxed);
            Arc::new(Pooled {
                allocator,
                recording: AtomicBool::new(false),
                state: Mutex::default(),
                idle_since: AtomicU64::new(0),
                born: crate::host::now_ms(),
                slot,
            })
        }
    };
    lock(&pooled).taken = taken;
    Ok(pooled)
}

/// Opens the closed list `list`, of `kind`, for recording on one of this
/// thread's allocators: the lease it holds until its recording is done
/// with. The list's earlier submission need not have finished.
pub(crate) fn open(kind: usize, list: &ID3D12GraphicsCommandList) -> windows::core::Result<Lease> {
    // SAFETY: a closed list of ours, onto an allocator of its type no other
    // list is recording on.
    open_with(kind, |allocator| unsafe { list.Reset(allocator, None) }).map(|(lease, ())| lease)
}

/// [`open`] for the small lists (sent ahead of a submission, copies): with
/// `LARP_ALLOCATOR_SPLIT=1`, on allocators the title's recordings never use.
pub(crate) fn open_small(kind: usize, list: &ID3D12GraphicsCommandList) -> windows::core::Result<Lease> {
    CLASS.with(|c| c.set(1));
    let opened = open(kind, list);
    CLASS.with(|c| c.set(0));
    opened
}

/// A new list of `kind`, open for recording on one of this thread's
/// allocators, and its lease.
pub(crate) fn create(kind: usize, device: &ID3D12Device) -> windows::core::Result<(Lease, ID3D12GraphicsCommandList)> {
    // SAFETY: plain object creation, on an allocator of its type no other
    // list is recording on.
    open_with(kind, |allocator| unsafe { device.CreateCommandList(0, KINDS[kind], allocator, None) })
}

/// A new list of `kind`, closed, on no allocator ([`open`] opens it).
pub(crate) fn closed_list(kind: usize, device: &ID3D12Device) -> windows::core::Result<ID3D12GraphicsCommandList> {
    use windows::core::Interface;
    // SAFETY: plain object creation.
    unsafe { device.cast::<ID3D12Device4>()?.CreateCommandList1(0, KINDS[kind], D3D12_COMMAND_LIST_FLAG_NONE) }
}

const USED: usize = 0;
const RESET: usize = 1;
const LISTS: usize = 2;
const SKIPPED: usize = 3;
const ALIVE: usize = 4;
const TRIMMED: usize = 5;
/// Allocators destroyed idle since the start ([`trim_idle`]).
static TRIMMED_ALL: AtomicU64 = AtomicU64::new(0);
/// Since the last report: allocators a list was opened on in a frame
/// (counted once a frame each), allocator resets, lists opened on them,
/// host lists a submission did not send as they held nothing
/// ([`skipped`]); and allocators alive.
static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// A submission did not send a host list: it was given back with nothing
/// recorded since (a title list submitted again with no reset).
pub(crate) fn skipped() {
    COUNTS[SKIPPED].fetch_add(1, Relaxed);
}

/// Since the last report (diagnostics): host lists sent that hold no work
/// by `crate::host::HostList::untouched` (no draw, dispatch, copy, clear,
/// texture state or bottom-of-pipe write; barriers on no texture and state
/// alone do not count).
#[cfg(feature = "diagnostics")]
static UNTOUCHED: AtomicU64 = AtomicU64::new(0);

/// A host list with no work by that measure was sent (diagnostics).
#[cfg(feature = "diagnostics")]
pub(crate) fn sent_untouched() {
    UNTOUCHED.fetch_add(1, Relaxed);
}

/// The report's line, per frame (every build, beside the host objects
/// made).
pub(crate) fn log(frames: f64) {
    let [used, reset, lists, skipped, trimmed] = [USED, RESET, LISTS, SKIPPED, TRIMMED].map(|i| COUNTS[i].swap(0, Relaxed));
    let free = FREE.lock().unwrap_or_else(|e| e.into_inner()).iter().map(Vec::len).sum::<usize>();
    #[cfg(feature = "diagnostics")]
    let untouched = format!(
        "; host lists sent that hold no work (no draw, dispatch, copy, clear, texture state or bottom-of-pipe write) {:.1}",
        UNTOUCHED.swap(0, Relaxed) as f64 / frames
    );
    #[cfg(not(feature = "diagnostics"))]
    let untouched = "";
    tracing::debug!(
        "command allocators a frame: {:.1} recorded into, {:.1} lists opened on them ({:.1} an allocator), {:.1} reset; \
         {} alive, {free} of them reset and free, {trimmed} destroyed idle; host lists not sent as they held nothing {:.1}{untouched}",
        used as f64 / frames,
        lists as f64 / frames,
        lists as f64 / used.max(1) as f64,
        reset as f64 / frames,
        COUNTS[ALIVE].load(Relaxed),
        skipped as f64 / frames,
    );
}
