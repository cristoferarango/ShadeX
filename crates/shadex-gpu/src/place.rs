//! The metadata word of a place ([`shadex_shader::emit::place`]): the
//! element layout of the buffer view the host holds at a place of a view
//! table, which the translation reads beside the view's heap slot.
//!
//! The host makes the view at every place it lists, so it knows the title's
//! descriptor there: its format, its channels and how they convert. The word
//! says what a partial typed write must know to move only the bytes its
//! opcode names ([`Place`]), and what an element's bytes are for an element
//! index the console multiplies by them.
//!
//! A view that is not a typed buffer view (a structured one, a raw one, a
//! constant buffer) has no word: its element's size is the translation's own
//! stride, which its used-resource entry gives. So has a typed view of a
//! format this table does not lay out (typeless, depth, sRGB, video): the
//! accesses there keep the lowering they had, and nothing is guessed.

use shadex_shader::emit::place::{Class, Place};

use crate::descriptor::View;

/// The word of the view `view` shows at its place: 0 where it is no typed
/// buffer view of a format [`layout`] names.
pub(crate) fn word(view: &View) -> u32 {
    let Some((stride, raw, format)) = crate::descriptor::host::view_elements(view) else {
        return 0;
    };
    // A structured view's stride and a raw view's single byte are the
    // program's own: the word says nothing of them.
    if stride > 0 || raw {
        return 0;
    }
    place(format).map_or(0, Place::encode)
}

/// The place a typed buffer view of DXGI `format` has: its element's bytes,
/// its channels, the bytes each takes and how they convert. `None` for a
/// format whose layout this table does not name (a typeless, depth, sRGB or
/// video one), and for the numbers that are no DXGI format at all.
pub(crate) fn place(format: u32) -> Option<Place> {
    let (element, channels, width, class) = layout(format)?;
    Some(Place { element, width, channels, class })
}

/// A typed buffer view of DXGI `format`'s element: its bytes, its channels,
/// the bytes each takes, and how they convert. `None` for a format whose
/// layout this table does not name (a typeless, depth, sRGB or video one),
/// and for the numbers that are no DXGI format at all.
///
/// The numbers are DXGI's; the families are the console's (the format's
/// channels from the lowest bits up, the first the opcodes name). R9G9B9E5,
/// R11G11B10, R10G10B10A2, the 5_6_5, 5_5_5_1 and 4_4_4_4 packs, the
/// two-pixel 8_8_8_8 packs and B8G8R8A8 (whose first channel is the last the
/// opcodes name) are [`Class::Packed`]: their channels share bytes, so no
/// partial write is a store of whole dwords.
fn layout(format: u32) -> Option<(u32, u32, u32, Class)> {
    use Class::{Float, Packed, Sint, Snorm, Uint, Unorm};
    Some(match format {
        // R32G32B32A32, R32G32B32.
        2 => (16, 4, 4, Float),
        3 => (16, 4, 4, Uint),
        4 => (16, 4, 4, Sint),
        6 => (12, 3, 4, Float),
        7 => (12, 3, 4, Uint),
        8 => (12, 3, 4, Sint),
        // R16G16B16A16.
        10 => (8, 4, 2, Float),
        11 => (8, 4, 2, Unorm),
        12 => (8, 4, 2, Uint),
        13 => (8, 4, 2, Snorm),
        14 => (8, 4, 2, Sint),
        // R32G32.
        16 => (8, 2, 4, Float),
        17 => (8, 2, 4, Uint),
        18 => (8, 2, 4, Sint),
        // R10G10B10A2 and R11G11B10.
        24 | 25 | 26 => (4, 4, 1, Packed),
        // R8G8B8A8 (27 typeless and 29 sRGB share no layout with these).
        28 => (4, 4, 1, Unorm),
        30 => (4, 4, 1, Uint),
        31 => (4, 4, 1, Snorm),
        32 => (4, 4, 1, Sint),
        // R16G16.
        34 => (4, 2, 2, Float),
        35 => (4, 2, 2, Unorm),
        36 => (4, 2, 2, Uint),
        37 => (4, 2, 2, Snorm),
        38 => (4, 2, 2, Sint),
        // R32 (39 typeless and 40 D32_FLOAT share no layout with these).
        41 => (4, 1, 4, Float),
        42 => (4, 1, 4, Uint),
        43 => (4, 1, 4, Sint),
        // R8G8.
        49 => (2, 2, 1, Unorm),
        50 => (2, 2, 1, Uint),
        51 => (2, 2, 1, Snorm),
        52 => (2, 2, 1, Sint),
        // R16 (53 typeless and 55 D16_UNORM share no layout with these).
        54 => (2, 1, 2, Float),
        56 => (2, 1, 2, Unorm),
        57 => (2, 1, 2, Uint),
        58 => (2, 1, 2, Snorm),
        59 => (2, 1, 2, Sint),
        // R8 (60 typeless; 65 A8_UNORM's one channel is not the first the
        // opcodes name).
        61 => (1, 1, 1, Unorm),
        62 => (1, 1, 1, Uint),
        63 => (1, 1, 1, Snorm),
        64 => (1, 1, 1, Sint),
        // R9G9B9E5_SHAREDEXP. (R8G8_B8G8 and G8R8_G8B8 are two pixels an
        // element, which no typed store addresses one channel of.)
        67 => (4, 4, 1, Packed),
        // B5G6R5 and B5G5R5A1.
        85 | 86 => (2, 4, 1, Packed),
        // B8G8R8A8, its typeless twin and its sRGB form: the first channel
        // the opcodes name is the last in the element.
        87 | 90 | 91 => (4, 4, 1, Packed),
        // B4G4R4A4.
        115 => (2, 4, 1, Packed),
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    /// D3D12's buffer dimension, in a view description's second word.
    const BUFFER: u32 = 1;

    fn desc(format: u32, stride: u32, raw: bool) -> [u32; 10] {
        [format, BUFFER, 0, 16, stride, u32::from(raw), 0, 0, 0, 0]
    }

    fn shader(format: u32, stride: u32, raw: bool) -> View {
        View::Shader(0, Some(desc(format, stride, raw)))
    }

    #[test]
    fn a_typed_view_word_says_its_element() {
        let cases = [
            // (DXGI format, bytes an element, channels, bytes a channel, class)
            (2, 16, 4, 4, Class::Float),
            (10, 8, 4, 2, Class::Float),
            (11, 8, 4, 2, Class::Unorm),
            (13, 8, 4, 2, Class::Snorm),
            (14, 8, 4, 2, Class::Sint),
            (16, 8, 2, 4, Class::Float),
            (28, 4, 4, 1, Class::Unorm),
            (32, 4, 4, 1, Class::Sint),
            (34, 4, 2, 2, Class::Float),
            (41, 4, 1, 4, Class::Float),
            (42, 4, 1, 4, Class::Uint),
            (49, 2, 2, 1, Class::Unorm),
            (54, 2, 1, 2, Class::Float),
            (61, 1, 1, 1, Class::Unorm),
            (24, 4, 4, 1, Class::Packed),
            (26, 4, 4, 1, Class::Packed),
            (87, 4, 4, 1, Class::Packed),
        ];
        for (format, element, channels, width, class) in cases {
            let word = word(&shader(format, 0, false));
            let place = Place::decode(word).unwrap_or_else(|| panic!("format {format}"));
            assert_eq!(
                (place.element, place.channels, place.width, place.class),
                (element, channels, width, class),
                "format {format}"
            );
            // The size `resource::element` gives the format is the one the
            // word's element has (the formats every buffer view may take).
            if let Some((bytes, _)) = crate::resource::element(format) {
                assert_eq!(u64::from(place.element), bytes, "format {format}");
            }
        }
    }

    #[test]
    fn a_view_with_no_element_layout_has_no_word() {
        // A structured view: its stride is the program's.
        assert_eq!(word(&shader(0, 16, false)), 0);
        // A raw view.
        assert_eq!(word(&shader(0, 0, true)), 0);
        // A typeless format, an sRGB one, a depth one, a format of no DXGI
        // number, and a view that is no buffer view at all.
        for format in [0, 1, 9, 15, 27, 29, 33, 39, 40, 48, 53, 55, 60, 65, 70, 189, 999] {
            assert_eq!(word(&shader(format, 0, false)), 0, "format {format}");
        }
        assert_eq!(word(&View::Constant(0, 16)), 0);
        assert_eq!(word(&View::Sampler([0; 13])), 0);
    }

    #[test]
    fn an_unordered_view_says_the_same() {
        let uav = View::Unordered(0, 0, Some(desc(12, 0, false)));
        let place = Place::decode(word(&uav)).expect("R16G16B16A16_UINT");
        assert_eq!((place.element, place.channels, place.width, place.class), (8, 4, 2, Class::Uint));
        assert!(place.class.integer() && place.class.raw());
    }

    #[test]
    fn a_placed_buffer_view_says_the_same() {
        // The view of memory the title placed: its resource description says
        // a buffer in its first word, its view description a format.
        let mut resource = [0u32; 14];
        resource[0] = BUFFER;
        let mut view = [0u32; 16];
        view[..10].copy_from_slice(&desc(43, 0, false));
        view[1] = BUFFER;
        let placed = View::Placed(false, resource, view);
        let place = Place::decode(word(&placed)).expect("R32_SINT");
        assert_eq!((place.element, place.channels, place.width, place.class), (4, 1, 4, Class::Sint));
        assert!(place.class.integer());
    }

    #[test]
    fn every_format_of_the_table_agrees_with_the_element_size() {
        // The formats the table names, against `resource::element`, whose
        // ranges are the DXGI families': an element of a named format is
        // never one of the sizes the table would contradict.
        for format in 1..=120u32 {
            let Some((bytes, _)) = crate::resource::element(format) else {
                continue;
            };
            if let Some((element, _, _, _)) = layout(format) {
                assert_eq!(u64::from(element), bytes, "format {format}");
            }
        }
    }
}
