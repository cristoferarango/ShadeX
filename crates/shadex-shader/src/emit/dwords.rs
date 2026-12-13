//! The table places whose typed accesses are whole dwords, and so are the
//! console's own byte enables through a raw view of the same bytes
//! ([`super::place::RAW_VIEW`]).
//!
//! DXIL's typed UAV store writes all four channels of the view (the
//! validator refuses a mask that leaves any of them alone: "store on typed
//! uav must write to all four components of the UAV"). A store of fewer
//! channels therefore reads the element, keeps the channels its opcode does
//! not name and writes the four back: a read-modify-write the console's
//! `buffer_store_format_x` does not do, since it writes the bytes of its own
//! channels under their byte enables and leaves the rest as they were. Two
//! *waves* writing different channels of one element at the same time then
//! lose an update (lanes of one wave cannot interleave: a wave runs an
//! instruction to completion).
//!
//! A view whose channels are whole dwords of an unconverted class
//! ([`super::place::Place::whole_dwords`]) needs no conversion, so a store
//! of some of its channels is the dwords themselves, written through a raw
//! buffer view of the same bytes: exactly the console's byte enables, and no
//! read. So is an access at a byte offset, which a typed access cannot name
//! at all (a typed access is of an element, and the element's real size is
//! the view's, which only the place's word says). A load at the element is
//! left to the typed view, which places it exactly.
//!
//! The host makes that raw view where the program reaches the place as such
//! an access only ([`Lower::places_as_dwords`]). Two lowerings follow:
//!
//! - [`Dword::Branch`]: every access is a store at its element (byte offset
//!   0), so the place keeps a typed store as well, and the word's bit says
//!   which the host showed ([`super::place::RAW_VIEW`]). The typed store is
//!   the arm a view the host could not twin keeps.
//! - [`Dword::Required`]: some access is at a byte offset of the element, so
//!   no typed access names it: the raw view is the place's only lowering,
//!   the host shows one (a null raw view, reading zeros and dropping writes,
//!   where it has none, which it says), and no typed arm is emitted. Every
//!   other access through the place, at its element too, is served through
//!   that same raw view.
//!
//! A place the program reaches any other way is left out: a `d16` access
//! moves halves ([`super::halves`]), a scalar or raw access has its own
//! lowering, a `format_*_y` and its kind is refused, a load of the element
//! is the typed view's (a store there keeps its read), and a descriptor
//! picked at run time from the table is not a place at all. So is every
//! place of a table the program also picks from at run time, for the reason
//! [`super::halves::Lower::places_read_as_halves`] gives.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::gfx10::{Fields, NULL, Operand};
use crate::ir::Inst;
use crate::native::RootType;
use crate::resource::{Role, Source};

use super::Lower;

/// How a program reaches a place it may be shown a raw view at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Dword {
    /// A typed store of whole dwords at byte offset 0: the raw view is shown
    /// where the place's word says so ([`super::place::RAW_VIEW`]), and the
    /// typed store is kept for the views a title binds there that the host
    /// cannot twin.
    Branch,
    /// A typed load, or a typed store at a byte offset: no typed access
    /// names it, so the raw view is the place's only lowering and the host
    /// shows one.
    Required,
}

/// What one access through a place is: a load or a store, and whether it
/// names its element alone (a typed access places it exactly) or a byte of
/// it, which no typed access names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// A load or store of its element: a typed access places it exactly.
    Element { store: bool },
    /// A load or store at a byte offset of its element: a typed access
    /// cannot name one, so the place has no typed lowering for it.
    Byte { store: bool, off: u32 },
}

impl<'a> Lower<'a> {
    /// The table places ([`Lower::table_place`]) every access through which
    /// is a typed load or store of whole dwords ([`dword_access`]), with how
    /// each is served ([`Dword`]). A place the program reaches any other way
    /// is left out, and so is every place of a table it also picks from at
    /// run time.
    ///
    /// A load at the place's element leaves it out too: a typed load places
    /// it exactly, and so does the store, which keeps its read (the raw view
    /// is not made at a place a typed access still names). A place one
    /// access of which is at a byte offset is [`Dword::Required`] whatever
    /// else reaches it: the raw view is its only lowering, and the accesses
    /// at its element are served through it as well (the same bytes, at a
    /// byte address the element's size makes).
    pub(super) fn places_as_dwords(&self) -> BTreeMap<(u8, u32), Dword> {
        let mut places: BTreeMap<(u8, u32), Dword> = BTreeMap::new();
        let mut other = BTreeSet::new();
        let mut exact = BTreeSet::new();
        let mut picked = HashSet::new();
        for d in &self.x.res.descriptors {
            if d.role == Role::Sampler {
                continue;
            }
            let inst = self
                .x
                .p
                .blocks
                .get(d.site.0)
                .and_then(|b| b.insts.get(d.site.1));
            let reach = inst.filter(|_| matches!(d.source, Source::Loaded { .. })).and_then(dword_access);
            for leaf in d.source.leaves() {
                let Source::Loaded { load, .. } = leaf else {
                    continue;
                };
                let Some(a) = self.scalar.get(load) else {
                    continue;
                };
                if a.dynamic.is_some() {
                    if let Some(rp) = self.x.native.layout.get(a.param)
                        && rp.root == RootType::Table
                    {
                        picked.insert(rp.slot);
                    }
                } else if let Some(place) = self.table_place(leaf) {
                    match reach {
                        Some(Reach::Element { store: true }) => {
                            places.entry(place).or_insert(Dword::Branch);
                        }
                        Some(Reach::Element { store: false }) => {
                            exact.insert(place);
                        }
                        Some(Reach::Byte { .. }) => {
                            places.insert(place, Dword::Required);
                        }
                        None => {
                            other.insert(place);
                        }
                    }
                }
            }
        }
        places.retain(|p, d| {
            if picked.contains(&p.0) || other.contains(p) {
                return false;
            }
            *d == Dword::Required || !exact.contains(p)
        });
        places
    }

    /// The place `src`, reached by `inst`, is one whose accesses are whole
    /// dwords ([`Self::places_as_dwords`]), and how it is served.
    pub(super) fn dword_place(&self, src: &Source, inst: &Inst) -> Option<Dword> {
        let place = self.table_place(src)?;
        let reach = dword_access(inst)?;
        match *self.dword_only.get(&place)? {
            // A place lowered through the branch serves the accesses at its
            // element it was found with; any other access is not its
            // (`places_as_dwords` kept them out).
            Dword::Branch if reach == (Reach::Element { store: true }) => Some(Dword::Branch),
            Dword::Branch => None,
            Dword::Required => Some(Dword::Required),
        }
    }
}

/// What `inst` is, if it is a typed buffer access of whole dwords: a
/// `buffer_load_format_*` or `buffer_store_format_*` of one to four channels
/// (not the `d16` form, whose channels are two bytes and which
/// [`super::halves`] handles), at a byte offset the code fixes.
fn dword_access(inst: &Inst) -> Option<Reach> {
    let name = inst.name();
    if name.contains("_d16_") {
        return None;
    }
    let rest = name.strip_prefix("buffer_")?;
    let (store, channels) = match rest.strip_prefix("load_format_") {
        Some(c) => (false, c),
        None => (true, rest.strip_prefix("store_format_")?),
    };
    // The console numbers a channel as well (`format_y`, `format_zw`): a
    // typed access of those is one the lowering refuses, not one of these.
    if !matches!(channels, "x" | "xy" | "xyz" | "xyzw") {
        return None;
    }
    let off = constant_offset(inst)?;
    // A raw access is of dwords: its byte address must be one, and the
    // element's size is a multiple of four (`Place::whole_dwords`), so the
    // access's own offset must be too.
    if !off.is_multiple_of(4) {
        return None;
    }
    Some(match off {
        0 => Reach::Element { store },
        off => Reach::Byte { store, off },
    })
}

/// Whether `inst` names its element and nothing else: no offset in the
/// instruction, none in a register it adds (`offen`), and no base of its own
/// (`soffset`, the console's own offset, which the host's view begins at).
///
/// A typed access of DXIL places only a whole element, so an access with an
/// offset has no typed lowering: at a place whose accesses are whole dwords
/// the raw view is its lowering ([`Reach::Byte`]), and at any other place it
/// is refused rather than written to the wrong element.
///
/// Read off the program's own fields, never off the offset value a lowering
/// builds for the emitted module: there a constant is named by its number in
/// the module's table, and that number is not the value it names (the first
/// constant made is not necessarily a zero, so a test for one as `Const(0)`
/// refused nearly every typed load of the title).
pub(crate) fn at_its_element(inst: &Inst) -> bool {
    let Fields::Buffer { offset, soffset, offen, .. } = &inst.fields else {
        return false;
    };
    !*offen && *offset == 0 && matches!(soffset, Operand::Scalar { code: NULL, .. } | Operand::Const(128))
}

/// The byte offset `inst` adds to its element index, if the code fixes it:
/// the instruction's own offset and a scalar offset that is a constant.
/// `None` for one a register holds (nothing aligns it) and for the offset
/// register of a table place (which names the place, not bytes of it).
fn constant_offset(inst: &Inst) -> Option<u32> {
    let Fields::Buffer { offset, soffset, offen, .. } = &inst.fields else {
        return None;
    };
    if *offen {
        return None;
    }
    let mut off = u32::from(*offset);
    match *soffset {
        Operand::Scalar { code: NULL, .. } | Operand::Const(128) => {}
        Operand::Const(k) => off = off.wrapping_add(u32::from(k)),
        _ => return None,
    }
    Some(off)
}
