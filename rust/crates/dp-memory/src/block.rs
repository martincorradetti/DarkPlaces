//! What the pools and blocks look like in memory, and the only code that looks at it.
//!
//! A block from the system has space for alignment, a [`Header`], the data, and a check value:
//!
//! ```text
//! base ... | Header (its last field is a check value) | data | check value (4 bytes) | shift
//! ```
//!
//! The shift says what the alignment was, which C forgets. There is always space for it, because
//! no more than the alignment without one byte is left out at the start.
//!
//! With the feature `diagnostics`, an [`Origin`] is in front of the header. A pool has its
//! [`Counters`] behind the part that C knows.
//!
//! A block with pages of its own, see `Guard`, has nothing after the data except for the bytes
//! that are left up to the next page because of the alignment. They have the value [`AREA`], and
//! the shift is in the origin.
//!
//! Everything about a block is reached through one pointer to all of it. References to headers
//! and pools don't exist, not even for a moment, because others can change the links between
//! them.
//!
//! # Rules for all functions here
//!
//! - A pointer to a header or pool comes from this module and wasn't freed since.
//! - Whoever calls a function that uses links between blocks or pools has the lock.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::mem::{offset_of, size_of};
use core::ptr;

#[cfg(feature = "diagnostics")]
use crate::poison::{allow, forbid};

/// Neighbours in a ring of blocks: `llist_t`. The pool is a part of its ring.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Link {
    previous: *mut Link,
    next: *mut Link,
}

#[cfg(feature = "diagnostics")]
impl Link {
    /// Whether the neighbours are parts of blocks or the pool, whose own link is `ring`, and know
    /// this one, too. `known` knows the addresses of all headers.
    ///
    /// # Safety
    ///
    /// `this` and `ring` must exist, and so must all headers that are known.
    unsafe fn is_right(this: *mut Self, ring: *mut Self, known: impl Fn(usize) -> bool) -> bool {
        let is_link = |link: *mut Self| {
            let header = link.addr().wrapping_sub(offset_of!(Header, link));
            link == ring || known(header)
        };
        // SAFETY: the neighbours are only looked at if they exist.
        unsafe {
            let Self { previous, next } = *this;
            is_link(previous)
                && is_link(next)
                && (*previous).next == this
                && (*next).previous == this
        }
    }
}

/// Where C or Rust code asked for something, for messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// The name of the file. It is a constant of the program, or null.
    pub file: *const c_char,
    /// The line.
    pub line: c_int,
}

/// `memheader_t`, in front of the data of a block. C code only knows this if `zone.c` is used.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Header {
    base: *mut c_void,
    link: Link,
    pool: *mut Pool,
    size: usize,
    file: *const c_char,
    line: c_int,
    check: c_uint,
}

/// `mempool_t`. C code reads the sizes.
#[repr(C)]
pub struct Pool {
    check_start: c_uint,
    ring: Link,
    flags: c_uint,
    size: usize,
    real_size: usize,
    shown_size: usize,
    next: *mut Pool,
    parent: *mut Pool,
    file: *const c_char,
    line: c_int,
    name: [c_char; NAME],
    check_end: c_uint,
}

/// What has happened to blocks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// The most bytes that were in use at once.
    pub peak: usize,
    /// How many blocks there are.
    pub blocks: usize,
    /// How many there have been.
    pub made: u64,
    /// The bytes of all those together.
    pub made_bytes: u64,
}

/// A pool with what C doesn't know about.
#[repr(C)]
struct Whole {
    pool: Pool,
    counters: Counters,
    /// The number of its name, see `Tracker`.
    #[cfg(feature = "diagnostics")]
    name: u32,
    /// The first thread that allocated something from it, or 0.
    #[cfg(feature = "diagnostics")]
    thread: u32,
}

/// The size of the memory that a pool needs.
pub const POOL_SPACE: usize = size_of::<Whole>();

/// When and by whom something was done.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// The frame.
    pub frame: u32,
    /// Which thread it was. Only known if blocks are tracked.
    pub thread: u32,
    /// Nanoseconds since the start. Only known if blocks are tracked.
    pub time: u64,
}

/// What is known about a block in diagnostic builds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    /// When it was allocated.
    pub moment: Moment,
    /// Which block it was, starting with 1.
    pub sequence: u64,
    /// The number of the place, see `Tracker`.
    pub place: u32,
    /// The shift of a block with pages of its own, plus one. Others have 0.
    pub guarded: u32,
}

/// The space for an [`Origin`], which keeps the data aligned as without it. Each block needs this in
/// addition to [`OVERHEAD`].
pub const EXTRA: usize = if cfg!(feature = "diagnostics") {
    size_of::<Origin>().next_multiple_of(16)
} else {
    0
};

/// All that is in front of the data.
#[cfg(feature = "diagnostics")]
pub(crate) const FRONT: usize = EXTRA + size_of::<Header>();

/// Space for the name of a pool, with the zero at the end.
pub const NAME: usize = 128;
/// What a block needs besides its data and alignment.
pub const OVERHEAD: usize = size_of::<Header>() + size_of::<u32>();

/// How the check values are made. They depend on where they are, so that a copy of one is wrong
/// in another place.
#[derive(Clone, Copy)]
pub struct Seed(pub u32);

impl Seed {
    fn at<T>(self, place: *const T) -> u32 {
        (self.0 ^ place.addr() as u32).wrapping_add(self.0)
    }
}

/// Which check value of a block or pool was overwritten.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The one in front of the data.
    Front,
    /// The one after it.
    End,
}

/// The size of the memory that a block needs, or `None` if there can't be so much.
pub fn space(size: usize, alignment: usize) -> Option<usize> {
    size.checked_add(alignment)?.checked_add(OVERHEAD + EXTRA)
}

impl Header {
    /// The block with this data.
    ///
    /// # Safety
    ///
    /// The data must come from [`Header::data`], see the rules of the module.
    pub unsafe fn of(data: *mut c_void) -> *mut Self {
        // SAFETY: the header is right in front of the data, in the same memory.
        unsafe { data.cast::<Self>().sub(1) }
    }

    /// Its data.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn data(this: *mut Self) -> *mut c_void {
        // SAFETY: the data comes right after the header.
        unsafe { this.add(1).cast() }
    }

    /// Prepares a new block, which isn't in the ring of its pool yet. The data isn't set.
    ///
    /// # Safety
    ///
    /// `base` must have [`space`] for this size and alignment, and the alignment must be a power
    /// of two.
    pub unsafe fn write(
        base: *mut u8,
        pool: *mut Pool,
        size: usize,
        alignment: usize,
        place: Place,
        seed: Seed,
    ) -> *mut Self {
        // SAFETY: at most `alignment - 1` bytes are left out, so that all of it fits. The system
        // aligns the base for any type, and so for the header if the alignment is smaller.
        unsafe {
            let data = base.addr() + EXTRA + size_of::<Self>();
            let gap = data.wrapping_neg() & (alignment - 1);
            let this = base.add(gap + EXTRA).cast::<Self>();
            #[cfg(feature = "diagnostics")]
            Self::set_origin(this, Origin::default());
            Self::write_at(this, base, pool, size, place, seed);
            let end = Self::end(this);
            end.write_unaligned(seed.at(end));
            end.add(1)
                .cast::<u8>()
                .write(alignment.trailing_zeros() as u8);
            this
        }
    }

    /// Writes the header.
    ///
    /// # Safety
    ///
    /// There must be space for it, in the memory that starts at `base`.
    unsafe fn write_at(
        this: *mut Self,
        base: *mut u8,
        pool: *mut Pool,
        size: usize,
        place: Place,
        seed: Seed,
    ) {
        // SAFETY: the caller guarantees this.
        unsafe {
            this.write(Self {
                base: base.cast(),
                link: Link {
                    previous: ptr::null_mut(),
                    next: ptr::null_mut(),
                },
                pool,
                size,
                file: place.file,
                line: place.line,
                check: seed.at(&raw const (*this).check),
            });
        }
    }

    /// Like [`Header::write`], for a block with pages of its own. Its data is at `data`, with
    /// `rest` more bytes behind it.
    ///
    /// # Safety
    ///
    /// All of that and [`FRONT`] bytes in front of it must be in the memory that starts at
    /// `base`.
    #[cfg(feature = "diagnostics")]
    pub(crate) unsafe fn write_guarded(
        (base, data, rest): (*mut u8, *mut u8, usize),
        pool: *mut Pool,
        size: usize,
        alignment: usize,
        place: Place,
        seed: Seed,
    ) -> *mut Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            let this = data.cast::<Self>().sub(1);
            let origin = Origin {
                guarded: alignment.trailing_zeros() + 1,
                ..Origin::default()
            };
            Self::set_origin(this, origin);
            Self::write_at(this, base, pool, size, place, seed);
            data.add(size).write_bytes(AREA, rest);
            this
        }
    }

    /// How many bytes there are after the data of a block with pages of its own, or `None` for
    /// another block.
    #[cfg(feature = "diagnostics")]
    unsafe fn rest(this: *mut Self) -> Option<usize> {
        // SAFETY: all callers have a block that exists.
        unsafe {
            let shift = Self::origin(this).guarded.checked_sub(1)?;
            let size = (*this).size;
            Some(guarded_size(size, 1_usize.wrapping_shl(shift)).wrapping_sub(size))
        }
    }

    /// What is known about how it was allocated.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn origin(this: *mut Self) -> Origin {
        // SAFETY: there is space for this in front of each header.
        unsafe { this.byte_sub(EXTRA).cast::<Origin>().read() }
    }

    /// Changes it.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn set_origin(this: *mut Self, origin: Origin) {
        // SAFETY: as above.
        unsafe { this.byte_sub(EXTRA).cast::<Origin>().write(origin) };
    }

    /// Its alignment.
    unsafe fn alignment(this: *mut Self) -> usize {
        #[cfg(feature = "diagnostics")]
        // SAFETY: all callers have a block that exists.
        if let Some(shift) = unsafe { Self::origin(this) }.guarded.checked_sub(1) {
            return 1_usize.wrapping_shl(shift);
        }
        // SAFETY: the byte comes right after the check value at the end.
        1_usize.wrapping_shl(unsafe { Self::end(this).add(1).cast::<u8>().read() }.into())
    }

    unsafe fn end(this: *mut Self) -> *mut u32 {
        // SAFETY: the check value comes right after the data.
        unsafe { Self::data(this).byte_add((*this).size).cast() }
    }

    /// The check value that was overwritten, if any.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn damage(this: *mut Self, seed: Seed) -> Option<Side> {
        // SAFETY: the size is right if the check value after it is. The one at the end isn't
        // looked at otherwise.
        unsafe {
            if (*this).check != seed.at(&raw const (*this).check) {
                return Some(Side::Front);
            }
            let end = Self::end(this);
            #[cfg(feature = "diagnostics")]
            if let Some(rest) = Self::rest(this) {
                let wrong = Damage::find(end.cast(), rest, 0, |_| AREA);
                return wrong.map(|_| Side::End);
            }
            (end.read_unaligned() != seed.at(end)).then_some(Side::End)
        }
    }

    /// The pool that it belongs to.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn pool(this: *mut Self) -> *mut Pool {
        // SAFETY: the caller guarantees this.
        unsafe { (*this).pool }
    }

    /// The size of its data.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn size(this: *mut Self) -> usize {
        // SAFETY: the caller guarantees this.
        unsafe { (*this).size }
    }

    /// Where it was allocated.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn place(this: *mut Self) -> Place {
        // SAFETY: the caller guarantees this.
        unsafe {
            Place {
                file: (*this).file,
                line: (*this).line,
            }
        }
    }

    /// Whether its neighbours in the ring know it.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn is_linked(this: *mut Self) -> bool {
        // SAFETY: neighbours in a ring are valid. The strict mode tests that before.
        unsafe {
            let link = &raw mut (*this).link;
            let Link { previous, next } = *link;
            (*previous).next == link && (*next).previous == link
        }
    }

    /// Takes it out of its pool, and returns the memory from the system.
    ///
    /// # Safety
    ///
    /// See the rules of the module. It must be in the ring.
    pub unsafe fn unlink(this: *mut Self) -> *mut u8 {
        // SAFETY: as above, and a block's pool exists as long as the block.
        unsafe {
            let Link { previous, next } = (*this).link;
            (*previous).next = next;
            (*next).previous = previous;
            let (pool, size) = ((*this).pool, (*this).size);
            (*pool).size = (*pool).size.wrapping_sub(size);
            let space = Self::alignment(this).wrapping_add(OVERHEAD + size);
            (*pool).real_size = (*pool).real_size.wrapping_sub(space);
            (*Pool::counters_of(pool)).blocks -= 1;
            (*this).base.cast()
        }
    }
}

impl Pool {
    /// Prepares a new pool without blocks.
    ///
    /// # Safety
    ///
    /// `this` must have [`POOL_SPACE`], and `parent` be a pool or null.
    pub unsafe fn write(
        this: *mut Self,
        name: &CStr,
        flags: c_uint,
        parent: *mut Self,
        next: *mut Self,
        place: Place,
        seed: Seed,
    ) {
        let mut copy = [0; NAME];
        for (to, from) in copy[..NAME - 1].iter_mut().zip(name.to_bytes()) {
            *to = *from as c_char;
        }
        // SAFETY: the caller guarantees this.
        unsafe {
            let ring = &raw mut (*this).ring;
            this.write(Self {
                check_start: seed.at(&raw const (*this).check_start),
                ring: Link {
                    previous: ring,
                    next: ring,
                },
                flags,
                size: 0,
                real_size: size_of::<Self>(),
                shown_size: 0,
                next,
                parent,
                file: place.file,
                line: place.line,
                name: copy,
                check_end: seed.at(&raw const (*this).check_end),
            });
            Self::counters_of(this).write(Counters::default());
            #[cfg(feature = "diagnostics")]
            {
                (*this.cast::<Whole>()).name = 0;
                (*this.cast::<Whole>()).thread = 0;
            }
        }
    }

    /// Where its counters are.
    unsafe fn counters_of(this: *mut Self) -> *mut Counters {
        // SAFETY: each pool is a part of a `Whole`.
        unsafe { &raw mut (*this.cast::<Whole>()).counters }
    }

    /// The number of its name.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn name_number(this: *mut Self) -> u32 {
        // SAFETY: as above.
        unsafe { (*this.cast::<Whole>()).name }
    }

    /// Changes the number of its name.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn set_name_number(this: *mut Self, number: u32) {
        // SAFETY: as above.
        unsafe { (*this.cast::<Whole>()).name = number };
    }

    /// The first thread that allocated something from it, or 0.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn thread(this: *mut Self) -> u32 {
        // SAFETY: as above.
        unsafe { (*this.cast::<Whole>()).thread }
    }

    /// Changes this thread.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn set_thread(this: *mut Self, thread: u32) {
        // SAFETY: as above.
        unsafe { (*this.cast::<Whole>()).thread = thread };
    }

    /// The check value that was overwritten, if any.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn damage(this: *mut Self, seed: Seed) -> Option<Side> {
        // SAFETY: the caller guarantees this.
        unsafe {
            if (*this).check_start != seed.at(&raw const (*this).check_start) {
                return Some(Side::Front);
            }
            ((*this).check_end != seed.at(&raw const (*this).check_end)).then_some(Side::End)
        }
    }

    /// Whether the first and the last block know the pool. If not, it can't be used anymore.
    /// `known` knows the addresses of all headers.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn is_linked(this: *mut Self, known: impl Fn(usize) -> bool) -> bool {
        // SAFETY: the caller guarantees this.
        unsafe {
            let ring = &raw mut (*this).ring;
            Link::is_right(ring, ring, known)
        }
    }

    /// Counts a block that is about to be allocated.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn count(this: *mut Self, size: usize, space: usize) {
        // SAFETY: the caller guarantees this.
        unsafe {
            (*this).size = (*this).size.wrapping_add(size);
            (*this).real_size = (*this).real_size.wrapping_add(space);
            let counters = Self::counters_of(this);
            (*counters).peak = (*counters).peak.max((*this).size);
        }
    }

    /// Adds a block at the front.
    ///
    /// # Safety
    ///
    /// See the rules of the module. The block must be new.
    pub unsafe fn link(this: *mut Self, block: *mut Header) {
        // SAFETY: the ring has at least the pool itself.
        unsafe {
            let ring = &raw mut (*this).ring;
            let link = &raw mut (*block).link;
            let next = (*ring).next;
            *link = Link {
                previous: ring,
                next,
            };
            (*next).previous = link;
            (*ring).next = link;
            let counters = Self::counters_of(this);
            (*counters).blocks += 1;
            (*counters).made += 1;
            (*counters).made_bytes += (*block).size as u64;
        }
    }

    /// The block after this one, or the first one for null.
    ///
    /// # Safety
    ///
    /// See the rules of the module. The block must belong to the pool.
    pub unsafe fn block_after(this: *mut Self, block: *mut Header) -> Option<*mut Header> {
        // SAFETY: each link in the ring except for the pool's own is a part of a header.
        unsafe {
            let ring = &raw mut (*this).ring;
            let next = if block.is_null() {
                (*ring).next
            } else {
                (*block).link.next
            };
            (next != ring).then(|| next.byte_sub(offset_of!(Header, link)).cast())
        }
    }

    /// The pool that was made before this one, or null.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn next(this: *mut Self) -> *mut Self {
        // SAFETY: the caller guarantees this.
        unsafe { (*this).next }
    }

    /// Changes which pool comes next.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn set_next(this: *mut Self, next: *mut Self) {
        // SAFETY: the caller guarantees this.
        unsafe { (*this).next = next };
    }

    /// The pool that this one is a part of, or null.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn parent(this: *mut Self) -> *mut Self {
        // SAFETY: the caller guarantees this.
        unsafe { (*this).parent }
    }

    /// Where it was made.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn place(this: *mut Self) -> Place {
        // SAFETY: the caller guarantees this.
        unsafe {
            Place {
                file: (*this).file,
                line: (*this).line,
            }
        }
    }

    /// Its name, which ends with a zero.
    ///
    /// # Safety
    ///
    /// See the rules of the module. The name exists as long as the pool.
    pub unsafe fn name(this: *mut Self) -> *const c_char {
        // SAFETY: the caller guarantees this.
        unsafe { (&raw const (*this).name).cast() }
    }

    /// What `memlist` and `memstats` show of it.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn summary(this: *mut Self) -> Summary {
        // SAFETY: the caller guarantees this.
        unsafe {
            Summary {
                pool: this,
                name: (*this).name,
                flags: (*this).flags,
                size: (*this).size,
                real_size: (*this).real_size,
                shown_size: (*this).shown_size,
                is_empty: Self::block_after(this, ptr::null_mut()).is_none(),
                counters: *Self::counters_of(this),
            }
        }
    }

    /// Remembers the size that `memlist` has shown.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn set_shown(this: *mut Self, size: usize) {
        // SAFETY: the caller guarantees this.
        unsafe { (*this).shown_size = size };
    }
}

/// What a block looked like when it was made, for comparing it later.
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy)]
pub struct Copied {
    header: Header,
    origin: Origin,
    /// The byte after the check value at the end.
    shift: u8,
    /// How wide the check area is, which comes next. For a block with pages of its own, it is all
    /// that comes after the data.
    width: usize,
    /// Whether it is in no pool anymore. Then its links are null.
    is_freed: bool,
}

/// How many bytes a block with pages of its own uses from the start of its data up to the page
/// that nothing can use. The header in front of the data is aligned, too.
#[cfg(feature = "diagnostics")]
pub(crate) fn guarded_size(size: usize, alignment: usize) -> usize {
    size.next_multiple_of(alignment.max(align_of::<Origin>()))
}

/// What check areas and freed blocks are filled with.
#[cfg(feature = "diagnostics")]
pub const AREA: u8 = 0xc5;
/// See [`AREA`].
#[cfg(feature = "diagnostics")]
pub const FREED: u8 = 0xdd;

/// Bytes that aren't as they should be.
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damage {
    /// Where the first one is, from the start of the data.
    pub offset: isize,
    /// How many there are.
    pub count: usize,
    /// What is there now, from the first one on.
    pub found: [u8; 16],
    /// How many bytes of `found` belong to the same part of the block.
    pub shown: usize,
}

#[cfg(feature = "diagnostics")]
impl Damage {
    /// Compares bytes with what should be there.
    ///
    /// # Safety
    ///
    /// The bytes must be readable, `length` of them.
    unsafe fn find(
        start: *const u8,
        length: usize,
        offset: isize,
        expected: impl Fn(usize) -> u8,
    ) -> Option<Self> {
        // SAFETY: the caller guarantees this.
        let byte = |i: usize| unsafe { start.add(i).read() };
        let wrong = |&i: &usize| byte(i) != expected(i);
        let first = (0..length).find(wrong)?;
        let shown = (length - first).min(16);
        Some(Self {
            offset: offset + first as isize,
            count: (first..length).filter(wrong).count(),
            found: core::array::from_fn(|i| if i < shown { byte(first + i) } else { 0 }),
            shown,
        })
    }
}

#[cfg(feature = "diagnostics")]
impl Copied {
    /// Of a new block, which gets a check area with this width. There must be space for it, unless
    /// the block has pages of its own.
    ///
    /// # Safety
    ///
    /// See the rules of the module.
    pub unsafe fn new(this: *mut Header, width: usize) -> Self {
        // SAFETY: the area comes after the shift.
        unsafe {
            if let Some(rest) = Header::rest(this) {
                return Self {
                    header: *this,
                    origin: Header::origin(this),
                    shift: 0,
                    width: rest,
                    is_freed: false,
                };
            }
            let shift = Header::end(this).add(1).cast::<u8>();
            shift.add(1).write_bytes(AREA, width);
            Self {
                header: *this,
                origin: Header::origin(this),
                shift: *shift,
                width,
                is_freed: false,
            }
        }
    }

    /// The memory from the system.
    pub fn base(&self) -> *mut u8 {
        self.header.base.cast()
    }

    /// The size of the data.
    pub fn size(&self) -> usize {
        self.header.size
    }

    /// Where it was allocated.
    pub fn place(&self) -> Place {
        Place {
            file: self.header.file,
            line: self.header.line,
        }
    }

    /// When it was allocated, and more.
    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// Allows the engine to use the data, and nothing else of the block except for the size, which
    /// `Mem_Size` reads. This only matters for AddressSanitizer.
    ///
    /// # Safety
    ///
    /// As for [`Copied::damage`].
    pub(crate) unsafe fn close(&self, this: *mut Header) {
        // SAFETY: all of this is in the memory of the block.
        unsafe {
            let base = self.base();
            let size = (&raw const (*this).size).cast::<u8>();
            forbid(base, size.addr() - base.addr());
            let after = size.add(size_of::<usize>());
            let data = Header::data(this).cast::<u8>();
            forbid(after, data.addr() - after.addr());
            forbid(data.add(self.size()), self.behind());
        }
    }

    /// Forbids to use the size and the data, too.
    ///
    /// # Safety
    ///
    /// The same.
    pub(crate) unsafe fn close_all(&self, this: *mut Header) {
        // SAFETY: as above.
        unsafe {
            let size = (&raw const (*this).size).cast::<u8>();
            let data = Header::data(this).cast::<u8>();
            forbid(size, data.addr() - size.addr() + self.size());
        }
    }

    /// Allows everything.
    ///
    /// # Safety
    ///
    /// The same.
    pub(crate) unsafe fn open(&self, this: *mut Header) {
        // SAFETY: as above.
        unsafe {
            let data = Header::data(this).cast::<u8>();
            let front = data.addr() - self.base().addr();
            allow(self.base(), front + self.size() + self.behind());
        }
    }

    /// How many bytes after the data are checked.
    fn behind(&self) -> usize {
        if self.origin.guarded != 0 {
            self.width
        } else {
            size_of::<u32>() + 1 + self.width
        }
    }

    /// Writes the header and what is in front of it. The links of a block in a pool stay as they
    /// are.
    unsafe fn write_front(&self, this: *mut Header) {
        // SAFETY: the caller has a block that existed with this header.
        unsafe {
            let link = if self.is_freed {
                Link {
                    previous: ptr::null_mut(),
                    next: ptr::null_mut(),
                }
            } else {
                (*this).link
            };
            this.write(Header {
                link,
                ..self.header
            });
            Header::set_origin(this, self.origin);
        }
    }

    /// Whether the neighbours are as they should be: `known` knows the addresses of all headers.
    /// If not, the pool can't be used anymore.
    ///
    /// # Safety
    ///
    /// The block must have existed, and its pool must exist.
    pub unsafe fn is_linked(&self, this: *mut Header, known: impl Fn(usize) -> bool) -> bool {
        // SAFETY: the neighbours are only looked at if they are parts of blocks or the pool.
        unsafe {
            let ring = &raw mut (*self.header.pool).ring;
            Link::is_right(&raw mut (*this).link, ring, known)
        }
    }

    /// What is wrong in front of the data and after it, except for the links of a block in a pool.
    ///
    /// # Safety
    ///
    /// `this` must be the block that this was made of, which wasn't given back to the system.
    pub unsafe fn damage(&self, this: *mut Header, seed: Seed) -> Option<Damage> {
        #[repr(C, align(16))]
        struct Front([u8; FRONT]);
        let mut expected = Front([0; FRONT]);
        // SAFETY: all of this is in the memory of the block, and `Front` has the same places.
        unsafe {
            let copy = (&raw mut expected).byte_add(EXTRA).cast::<Header>();
            (*copy).link = (*this).link;
            self.write_front(copy);
            let start = this.byte_sub(EXTRA).cast::<u8>();
            let expected = &expected.0;
            let front = Damage::find(start, FRONT, -(FRONT as isize), |i| expected[i]);
            if front.is_some() {
                return front;
            }
            let end = Header::end(this);
            let size = self.header.size as isize;
            if self.origin.guarded != 0 {
                return Damage::find(end.cast(), self.width, size, |_| AREA);
            }
            let check = seed.at(end).to_ne_bytes();
            let after = |i: usize| match i {
                0..4 => check[i],
                4 => self.shift,
                _ => AREA,
            };
            Damage::find(end.cast(), self.behind(), size, after)
        }
    }

    /// Writes what [`Copied::damage`] compares.
    ///
    /// # Safety
    ///
    /// The same.
    pub unsafe fn repair(&self, this: *mut Header, seed: Seed) {
        // SAFETY: as above.
        unsafe {
            self.write_front(this);
            let end = Header::end(this);
            if self.origin.guarded != 0 {
                end.cast::<u8>().write_bytes(AREA, self.width);
                return;
            }
            end.write_unaligned(seed.at(end));
            let shift = end.add(1).cast::<u8>();
            *shift = self.shift;
            shift.add(1).write_bytes(AREA, self.width);
        }
    }

    /// Says that the block was just taken out of its pool, and fills its data.
    ///
    /// # Safety
    ///
    /// As for [`Copied::damage`].
    pub unsafe fn retire(&mut self, this: *mut Header) {
        self.is_freed = true;
        // SAFETY: the caller guarantees this.
        unsafe {
            self.write_front(this);
            self.fill(this);
        }
    }

    /// Fills the data of a block that isn't used anymore.
    ///
    /// # Safety
    ///
    /// As for [`Copied::damage`].
    pub unsafe fn fill(&self, this: *mut Header) {
        // SAFETY: the data has this size.
        unsafe {
            Header::data(this)
                .cast::<u8>()
                .write_bytes(FREED, self.size())
        };
    }

    /// What was written into it since then.
    ///
    /// # Safety
    ///
    /// The same.
    pub unsafe fn written(&self, this: *mut Header) -> Option<Damage> {
        // SAFETY: the data has this size, and all of it was filled.
        unsafe { Damage::find(Header::data(this).cast(), self.size(), 0, |_| FREED) }
    }
}

/// A copy of what is known about a pool.
#[derive(Clone, Copy)]
pub struct Summary {
    /// Which one it is.
    pub pool: *mut Pool,
    /// Its name, with a zero at the end.
    pub name: [c_char; NAME],
    /// `POOLFLAG_TEMP` or 0.
    pub flags: c_uint,
    /// Bytes that were asked for.
    pub size: usize,
    /// Bytes from the system.
    pub real_size: usize,
    /// The size when `memlist` was last used.
    pub shown_size: usize,
    /// Whether it has no blocks.
    pub is_empty: bool,
    /// What has happened to its blocks.
    pub counters: Counters,
}

/// The sizes and offsets of [`Header`] and [`Pool`], to compare them with C.
pub const fn memory_layout() -> [usize; 19] {
    [
        size_of::<Header>(),
        offset_of!(Header, link),
        offset_of!(Header, pool),
        offset_of!(Header, size),
        offset_of!(Header, file),
        offset_of!(Header, line),
        offset_of!(Header, check),
        size_of::<Pool>(),
        offset_of!(Pool, ring),
        offset_of!(Pool, flags),
        offset_of!(Pool, size),
        offset_of!(Pool, real_size),
        offset_of!(Pool, shown_size),
        offset_of!(Pool, next),
        offset_of!(Pool, parent),
        offset_of!(Pool, file),
        offset_of!(Pool, line),
        offset_of!(Pool, name),
        offset_of!(Pool, check_end),
    ]
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    // As in `zone.h`. The tests compare each field.
    assert!(size_of::<Header>() == 56 && offset_of!(Header, size) == 32);
    assert!(size_of::<Pool>() == 216 && offset_of!(Pool, size) == 32);
    assert!(offset_of!(Pool, real_size) == 40);
};
