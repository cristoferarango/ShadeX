//! The table places whose typed stores are whole dwords, and so are the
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
//! read. The host makes that raw view where the program only ever stores
//! through the place ([`Lower::places_stored_as_dwords`]) and the word says
//! the view is one ([`super::place::RAW_VIEW`]); every other place keeps the
//! typed store with its read.
//!
//! A place the program reaches any other way is left out: a format *load*
//! converts by the view's format (a raw view would not), a `d16` access
//! moves halves ([`super::halves`]), a scalar or raw access has its own
//! lowering, and a descriptor picked at run time from the table is not a
//! place at all. So is every place of a table the program also picks from at
//! run time, for the reason [`super::halves::Lower::places_read_as_halves`]
//! gives.

use std::collections::{BTreeSet, HashSet};

use crate::ir::Inst;
use crate::native::RootType;
use crate::resource::{Role, Source};

use super::Lower;

impl<'a> Lower<'a> {
    /// The table places ([`Lower::table_place`]) every access through which
    /// is a typed store of its view's channels ([`stores_dwords`]). A place
    /// the program reaches any other way is left out, and so is every place
    /// of a table it also picks from at run time.
    pub(super) fn places_stored_as_dwords(&self) -> BTreeSet<(u8, u32)> {
        let mut stores = BTreeSet::new();
        let mut other = BTreeSet::new();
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
            let store = matches!(d.source, Source::Loaded { .. }) && inst.is_some_and(stores_dwords);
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
                    if store {
                        stores.insert(place);
                    } else {
                        other.insert(place);
                    }
                }
            }
        }
        stores.retain(|p| !other.contains(p) && !picked.contains(&p.0));
        stores
    }

    /// The place `src`, stored through by `inst`, is one whose stores are
    /// whole dwords ([`Self::places_stored_as_dwords`]), if it is one.
    pub(super) fn dword_place(&self, src: &Source, inst: &Inst) -> Option<(u8, u32)> {
        self.table_place(src).filter(|p| self.dword_only.contains(p) && stores_dwords(inst))
    }
}

/// Whether `inst` is a typed buffer store whose channels are whole dwords: a
/// `buffer_store_format_*` of one to four channels, not the `d16` form
/// (whose channels are two bytes, and which [`super::halves`] handles).
fn stores_dwords(inst: &Inst) -> bool {
    let name = inst.name();
    name.starts_with("buffer_store_format_")
        && !name.contains("_d16_")
        && matches!(
            name.strip_prefix("buffer_store_format_"),
            Some("x" | "xy" | "xyz" | "xyzw")
        )
}
