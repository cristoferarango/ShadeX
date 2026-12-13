//! The metadata word of a place: what the buffer view a program reaches at a
//! place of a table is, for the accesses whose element layout the program's
//! code does not say (a view picked at a place the code computes, or one the
//! title's descriptor lays out in a format the console's opcode does not
//! name).
//!
//! A place is a position in a view table: dword `addr / 32` of the title's
//! table, the index [`super::shader::SLOT_TABLES`] answers with the host view
//! slot there. The host knows the view at every place it lists (it makes the
//! view), so it knows the element's layout: this word carries it beside the
//! slot, one dword per place, written where the slot is written. A program
//! reads it with the same index it reads the slot with, so the word always
//! belongs to the descriptor actually selected, however the selection is
//! made (a place the code names, a place it computes, a root constant's
//! choice), and it moves with the descriptor when the title rewrites one.
//!
//! The word, bit by bit:
//!
//! - bits 0..3: bytes per element minus one (a typed view: 1..=16 bytes);
//! - bits 4..6: bytes per channel, as a power, `1 << code` (1, 2, 4, 8);
//! - bits 7..8: channels minus one (1..=4);
//! - bits 9..11: the class ([`Class`]), how the channels convert;
//! - bit 12: typed, a typed buffer view; 0 for a structured or raw one;
//! - bit 13: the view the host holds here is a raw buffer view of the same
//!   bytes ([`RAW_VIEW`]), so a store of some channels is their dwords;
//! - bits 14..31: free.
//!
//! Nothing is stored twice: the element's size is the channels' count times
//! their width for every format but the packed ones ([`Class::Packed`]: two
//! or more channels of one element that do not fall on bytes, R10G10B10A2,
//! R11G11B10, R5G6B5, and the formats whose channels are not in the order
//! the console's opcodes name them), where the element's size is its own
//! and a partial write cannot be a dword store at all.
//!
//! A word of 0 is "no metadata" ([`Place::decode`] answers `None`): a place
//! whose view is not a typed buffer view, or whose format the host cannot
//! lay out this way (a typeless or sRGB one, or one this table does not
//! name). An access at such a place keeps the lowering it had before this
//! table existed: nothing is guessed from a word that is not there.

/// Bits of an element's size minus one.
pub const ELEMENT_MASK: u32 = 0xF;
/// Where the channel width's power lies.
pub const WIDTH_SHIFT: u32 = 4;
/// The channel width's bits, as they lie in the word.
pub const WIDTH_MASK: u32 = 0x7 << WIDTH_SHIFT;
/// Where the channels' count minus one lies.
pub const CHANNELS_SHIFT: u32 = 7;
/// The channels' count's bits, as they lie in the word.
pub const CHANNELS_MASK: u32 = 0x3 << CHANNELS_SHIFT;
/// Where the class lies.
pub const CLASS_SHIFT: u32 = 9;
/// The class's bits, as they lie in the word.
pub const CLASS_MASK: u32 = 0x7 << CLASS_SHIFT;
/// A typed buffer view (0: a structured or raw one, or none).
pub const TYPED: u32 = 1 << 12;
/// The host holds a raw buffer view of the same bytes at this place, and the
/// program's raw accesses there are the console's own byte enables: set where
/// the view's channels are whole dwords in memory and need no conversion
/// ([`Place::whole_dwords`]) and every access the program makes through the
/// place is one a raw store writes ([`super::Lower::places_stored_as_dwords`]).
/// A store of some of the channels then writes those dwords and nothing else,
/// where a typed UAV store must write all four (DXIL refuses any other mask),
/// and a wave's store no longer puts back the channels another wave wrote.
pub const RAW_VIEW: u32 = 1 << 13;
/// The bits of the word this table uses.
pub const USED: u32 = ELEMENT_MASK | WIDTH_MASK | CHANNELS_MASK | CLASS_MASK | TYPED | RAW_VIEW;

/// The bits past those this table uses. They hold no size and no offset of a
/// view: a bound a stage needs travels in the fields above (a count of
/// channels, a width, the class), never as an absolute byte size or a byte
/// address, which these bits could not hold without truncating a large one
/// (a view of a whole heap's bytes). A word whose every field is at its
/// widest sets none of them (`the_widest_place_leaves_the_free_bits_clear`).
pub const FREE: u32 = !USED;

/// How a typed view's channels convert: the formats of a family, in the
/// order the console's buffer formats number them
/// ([`super::lower`]'s `buffer_format`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A float channel, stored as its bits (32-bit) or as a half (16-bit).
    Float = 0,
    /// An unsigned integer scaled to 0..=1 by the view's maximum.
    Unorm = 1,
    /// A signed integer scaled to -1..=1 by the view's maximum.
    Snorm = 2,
    /// An unsigned integer as a float, not scaled.
    Uscaled = 3,
    /// A signed integer as a float, not scaled.
    Sscaled = 4,
    /// An unsigned integer, kept as it is.
    Uint = 5,
    /// A signed integer, kept as it is.
    Sint = 6,
    /// Channels that do not fall on bytes (R10G10B10A2 and the rest), or
    /// whose order in the element is not the order the opcodes name.
    Packed = 7,
}

impl Class {
    /// The class of code `n`, if `n` is one.
    pub const fn of(n: u32) -> Option<Self> {
        Some(match n {
            0 => Self::Float,
            1 => Self::Unorm,
            2 => Self::Snorm,
            3 => Self::Uscaled,
            4 => Self::Sscaled,
            5 => Self::Uint,
            6 => Self::Sint,
            7 => Self::Packed,
            _ => return None,
        })
    }

    /// Whether the channels hold integers, as the view stores them (a
    /// `Uint` or `Sint` view; `Uscaled` and `Sscaled` ones hold floats that
    /// were integers).
    pub const fn integer(self) -> bool {
        matches!(self, Self::Uint | Self::Sint)
    }

    /// Whether the view scales integers into -1..=1 or 0..=1.
    pub const fn normalized(self) -> bool {
        matches!(self, Self::Unorm | Self::Snorm)
    }

    /// Whether a channel's bytes in memory are the bits the program would
    /// store for it without a conversion: a float channel's bits, or an
    /// integer channel's (as it keeps them). A normalized or scaled channel
    /// converts, and a packed element's channels share bytes.
    pub const fn raw(self) -> bool {
        matches!(self, Self::Float | Self::Uint | Self::Sint)
    }
}

/// What a place's word says of the view there: a typed buffer view's
/// element. A structured or raw view has no word (0): its element's size is
/// its used-resource entry's stride, which the program's code gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Bytes per element (1..=16).
    pub element: u32,
    /// Bytes per channel (1, 2, 4 or 8).
    pub width: u32,
    /// Channels in the element (1..=4).
    pub channels: u32,
    /// How the channels convert.
    pub class: Class,
}

impl Place {
    /// The word of `self`.
    pub fn encode(self) -> u32 {
        debug_assert!((1..=16).contains(&self.element), "{} bytes an element", self.element);
        debug_assert!(matches!(self.width, 1 | 2 | 4 | 8), "{} bytes a channel", self.width);
        debug_assert!((1..=4).contains(&self.channels), "{} channels", self.channels);
        let width = self.width.trailing_zeros() << WIDTH_SHIFT;
        let channels = (self.channels - 1) << CHANNELS_SHIFT;
        let class = (self.class as u32) << CLASS_SHIFT;
        (self.element - 1) | width | channels | class | TYPED
    }

    /// The place `word` describes, or `None` where the word says nothing of
    /// a typed view (0, or the bit that marks one clear).
    pub fn decode(word: u32) -> Option<Self> {
        if word & TYPED == 0 {
            return None;
        }
        Some(Self {
            element: (word & ELEMENT_MASK) + 1,
            width: 1 << ((word & WIDTH_MASK) >> WIDTH_SHIFT),
            channels: ((word & CHANNELS_MASK) >> CHANNELS_SHIFT) + 1,
            class: Class::of((word & CLASS_MASK) >> CLASS_SHIFT)?,
        })
    }

    /// The byte channel `channel` (0 the first the console's opcodes name)
    /// begins at in its element, and its width: the channels of a typed view
    /// that is not packed lie in order, the first at byte 0.
    pub fn channel_at(self, channel: u32) -> Option<(u32, u32)> {
        if self.class == Class::Packed || channel >= self.channels {
            return None;
        }
        Some((channel * self.width, self.width))
    }

    /// The bytes of an element the first `channels` channels cover, as
    /// `(first byte, width)`: what a typed store of that many channels
    /// writes, and all a store of them needs to write.
    pub fn span(self, channels: u32) -> Option<(u32, u32)> {
        if self.class == Class::Packed || channels == 0 || channels > self.channels {
            return None;
        }
        Some((0, channels * self.width))
    }

    /// Whether the element's channels are whole dwords in memory whose bytes
    /// are the bits a store of them gives, with nothing to convert: a float,
    /// unsigned or signed channel of four bytes, and no packed element. A
    /// store of some of the channels is then those dwords through a raw view
    /// of the same bytes ([`RAW_VIEW`]), the console's own byte enables.
    pub const fn whole_dwords(self) -> bool {
        self.class.raw() && self.width == 4 && self.element == self.channels * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [Class; 8] = [
        Class::Float,
        Class::Unorm,
        Class::Snorm,
        Class::Uscaled,
        Class::Sscaled,
        Class::Uint,
        Class::Sint,
        Class::Packed,
    ];

    #[test]
    fn every_field_round_trips() {
        for element in 1..=16u32 {
            for width in [1u32, 2, 4, 8] {
                for channels in 1..=4u32 {
                    for class in CLASSES {
                        let place = Place { element, width, channels, class };
                        let word = place.encode();
                        assert_eq!(word & !USED, 0, "{place:?} uses no bit past the table's");
                        assert_eq!(Place::decode(word), Some(place), "{place:?}");
                    }
                }
            }
        }
    }

    /// The word's widest fields set nothing past [`USED`]: a view's bound
    /// (its size, its bytes) is never in this word, so no large one is
    /// truncated here.
    #[test]
    fn the_widest_place_leaves_the_free_bits_clear() {
        let widest = Place { element: 16, width: 8, channels: 4, class: Class::Packed };
        let word = widest.encode();
        assert_eq!(word & FREE, 0, "{widest:?} sets a free bit");
        assert_eq!(USED | FREE, u32::MAX);
        assert_eq!(USED & FREE, 0);
    }

    #[test]
    fn no_metadata_is_a_word_of_zero() {
        assert_eq!(Place::decode(0), None);
        // A word that does not mark a typed view says nothing: a structured
        // or raw view's element size is its used-resource entry's stride.
        assert_eq!(Place::decode(ELEMENT_MASK & !TYPED), None);
        assert_eq!(Place::decode(0x7ff & !TYPED), None);
    }

    #[test]
    fn channels_lie_in_order_and_packed_ones_do_not() {
        let rgba = Place { element: 4, width: 1, channels: 4, class: Class::Unorm };
        assert_eq!(rgba.channel_at(0), Some((0, 1)));
        assert_eq!(rgba.channel_at(3), Some((3, 1)));
        assert_eq!(rgba.channel_at(4), None);
        assert_eq!(rgba.span(3), Some((0, 3)));
        assert_eq!(rgba.span(4), Some((0, 4)));
        assert_eq!(rgba.span(0), None);
        let wide = Place { element: 16, width: 4, channels: 4, class: Class::Float };
        assert_eq!(wide.channel_at(2), Some((8, 4)));
        assert_eq!(wide.span(2), Some((0, 8)));
        let packed = Place { element: 4, width: 1, channels: 4, class: Class::Packed };
        assert_eq!(packed.channel_at(0), None);
        assert_eq!(packed.span(4), None);
    }

    #[test]
    fn a_place_of_neither_kind_is_held_apart() {
        let integer = Place { element: 2, width: 2, channels: 1, class: Class::Uint };
        assert_eq!(Place::decode(integer.encode()), Some(integer));
        assert!(integer.class.integer() && integer.class.raw() && !integer.class.normalized());
        let unorm = Place { class: Class::Unorm, ..integer };
        assert!(unorm.class.normalized() && !unorm.class.raw() && !unorm.class.integer());
        let scaled = Place { class: Class::Uscaled, ..integer };
        assert!(!scaled.class.integer() && !scaled.class.raw() && !scaled.class.normalized());
    }

    /// A place whose channels are whole dwords needs no conversion, so a
    /// store of some of them is their dwords through a raw view; one whose
    /// channels are narrower, packed, or converted keeps the typed store.
    #[test]
    fn only_whole_dword_channels_are_raw() {
        for class in [Class::Float, Class::Uint, Class::Sint] {
            for channels in 1..=4u32 {
                let place = Place { element: 4 * channels, width: 4, channels, class };
                assert!(place.whole_dwords(), "{place:?}");
                // A padded element (no format of this table has one) is not
                // its channels' bytes.
                let padded = Place { element: 4 * channels + 4, ..place };
                assert!(!padded.whole_dwords(), "{padded:?}");
            }
        }
        for class in [Class::Unorm, Class::Snorm, Class::Uscaled, Class::Sscaled, Class::Packed] {
            let narrow = Place { element: 4, width: 1, channels: 4, class };
            assert!(!narrow.whole_dwords(), "{narrow:?}");
        }
        // R32G32B32: three dwords (an element of 12 bytes is not a power of
        // two, and its stride is its own: the host's window allows it).
        assert!(Place { element: 12, width: 4, channels: 3, class: Class::Float }.whole_dwords());
        // R16G16B16A16_FLOAT: four channels of two bytes.
        assert!(!Place { element: 8, width: 2, channels: 4, class: Class::Float }.whole_dwords());
    }
}
