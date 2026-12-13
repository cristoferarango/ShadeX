//! Buffer views a translated program stores through as raw dwords
//! (`shadex_shader::emit::HostShader::dword_views`).
//!
//! A typed UAV store must write all four channels of the view (DXIL refuses
//! any other mask), so a console `buffer_store_format_x` of fewer channels is
//! lowered by a translation as a read of the element with the channels its
//! opcode does not name kept and the four written back: a read-modify-write
//! the console does not make. Two *waves* writing different channels of one
//! element at once then lose an update.
//!
//! The console's own store writes the bytes of the channels its opcode names
//! under their byte enables and leaves the rest as they were. Where the
//! view's channels are whole dwords of an unconverted class
//! (`shadex_shader::emit::place::Place::whole_dwords`: four bytes a channel,
//! float, unsigned or signed, no packed element), those bytes are the dwords
//! themselves, so the store is a `rawBufferStore` through a raw buffer view
//! of the same bytes ([`twin`]): the same resource, the same byte range, and
//! every dword of the typed view its own dword. The host shows that view in a
//! slot of the stage's own list at the place and sets the place's
//! `RAW_VIEW` bit, and the translation takes the raw arm for the stores
//! there (it keeps the typed arm for the places no raw view was made at,
//! where the title's view is of another layout).
//!
//! Every other view keeps the typed store with its read: a format whose
//! channels are narrower than a dword, packed, or converted (normalized,
//! scaled) is not its channels' dwords, and a structured or raw view has no
//! element layout the translation names.

use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_TYPELESS;

use crate::descriptor::View;

/// D3D12's buffer dimension, in a view description's second word.
const BUFFER: u32 = 1;
/// `D3D12_BUFFER_UAV_FLAG_RAW`.
const RAW: u32 = 1;

/// The raw buffer view of the same bytes as `view`, if `view` is a typed
/// unordered access buffer view whose channels are whole dwords of an
/// unconverted class ([`crate::place`]): the same resource, every element's
/// channel a dword, from the byte the title's view begins at.
///
/// `None` for every other view: a shader resource view (nothing writes
/// through it), a structured or raw one, a view of another dimension, and
/// one whose format is narrower than a dword, packed or converted.
pub(crate) fn twin(view: &View) -> Option<View> {
    // The title's words: format, dimension, first element (two words),
    // elements, counter offset, stride, flags (`D3D12_UNORDERED_ACCESS_VIEW_DESC`
    // of a buffer: 8 bytes, then the union on 8).
    let View::Unordered(resource, counter, Some(words)) = view else {
        return None;
    };
    let (stride, raw, format) = crate::descriptor::host::view_elements(view)?;
    if words[1] != BUFFER || stride > 0 || raw {
        return None;
    }
    // A card that does not take a raw buffer view has nothing to be shown:
    // asked once, and said by `crate::caps` (the query is the card's own).
    if !crate::caps::raw_buffer() {
        return None;
    }
    let place = crate::place::place(format)?;
    if !place.whole_dwords() {
        return None;
    }
    let channels = u64::from(place.channels);
    let first = (u64::from(words[2]) | u64::from(words[3]) << 32).checked_mul(channels)?;
    let count = match words[4] {
        // (The title's "the rest of the buffer": every element to its end.)
        u32::MAX => u32::MAX,
        n => u32::try_from(u64::from(n).checked_mul(channels)?).ok()?,
    };
    // The raw view of the same bytes: `R32_TYPELESS` with the raw flag, its
    // elements the dwords of the byte range the typed view covers. Nothing
    // of another resource: `make` finds the copy by the buffer the view is
    // of (`descriptor::host::buffer_extent`) and moves the first dword by
    // that copy's offset, as for the title's own views.
    let mut raw = [0u32; 10];
    raw[0] = DXGI_FORMAT_R32_TYPELESS.0 as u32;
    raw[1] = BUFFER;
    raw[2] = first as u32;
    raw[3] = (first >> 32) as u32;
    raw[4] = count;
    raw[6] = 0;
    raw[7] = RAW;
    Some(View::Unordered(*resource, *counter, Some(raw)))
}

/// A translation that stores through table places as raw dwords: said once
/// per program, with the places and the stores lowered so.
pub(crate) fn translated(hash: &str, stage: &str, host: &shadex_shader::emit::HostShader) {
    if host.dword_views.is_empty() {
        return;
    }
    tracing::debug!(
        stage,
        hash,
        places = ?host.dword_views,
        accesses = host.dword_accesses,
        "typed stores of whole dwords: the shader stores through a raw view of the same bytes (places: root \
         parameter, dword), the console's own byte enables, with no read of the element"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A title buffer unordered access view's words: format, dimension,
    /// first element, elements, counter offset, stride, flags.
    fn words(format: u32, first: u64, count: u32, stride: u32, raw: bool) -> [u32; 10] {
        let mut w = [0u32; 10];
        w[0] = format;
        w[1] = BUFFER;
        w[2] = first as u32;
        w[3] = (first >> 32) as u32;
        w[4] = count;
        w[6] = stride;
        w[7] = u32::from(raw);
        w
    }

    fn uav(w: [u32; 10]) -> View {
        View::Unordered(0x1000, 0, Some(w))
    }

    /// The dwords of a raw view's words, as (first, count, format, raw).
    fn raw_parts(view: &View) -> (u64, u32, u32, bool) {
        let View::Unordered(_, _, Some(w)) = view else { panic!("a raw view is unordered") };
        (u64::from(w[2]) | u64::from(w[3]) << 32, w[4], w[0], w[7] != 0)
    }

    #[test]
    fn a_dword_view_of_some_channels_is_the_same_bytes_raw() {
        // R32G32_FLOAT: two dwords an element, at element 8 of the buffer.
        let view = uav(words(16, 8, 4, 0, false));
        let raw = twin(&view).expect("a raw view of R32G32_FLOAT");
        // 4 elements of 8 bytes from byte 64: 8 dwords from dword 16.
        assert_eq!(raw_parts(&raw), (16, 8, DXGI_FORMAT_R32_TYPELESS.0 as u32, true));
        // The same resource, and the same counter.
        let (View::Unordered(a, b, _), View::Unordered(c, d, _)) = (&view, &raw) else { panic!() };
        assert_eq!((a, b), (c, d));
        // R32_FLOAT: one dword an element.
        let one = twin(&uav(words(41, 3, 7, 0, false))).expect("a raw view of R32_FLOAT");
        assert_eq!(raw_parts(&one), (3, 7, DXGI_FORMAT_R32_TYPELESS.0 as u32, true));
        // R32G32B32A32_SINT, four channels.
        let four = twin(&uav(words(4, 0, 2, 0, false))).expect("a raw view of R32G32B32A32_SINT");
        assert_eq!(raw_parts(&four), (0, 8, DXGI_FORMAT_R32_TYPELESS.0 as u32, true));
        // The rest of the buffer stays the rest of it.
        let all = twin(&uav(words(16, 0, u32::MAX, 0, false))).expect("a raw view to the end");
        assert_eq!(raw_parts(&all), (0, u32::MAX, DXGI_FORMAT_R32_TYPELESS.0 as u32, true));
    }

    #[test]
    fn a_view_whose_channels_are_not_whole_dwords_keeps_the_typed_store() {
        // R16G16B16A16_FLOAT: four channels of two bytes (`crate::halves`
        // moves them, and a store of some of them keeps its read).
        assert!(twin(&uav(words(10, 0, 4, 0, false))).is_none());
        // R8G8B8A8_UNORM: four bytes, each a channel that converts.
        assert!(twin(&uav(words(28, 0, 4, 0, false))).is_none());
        // R10G10B10A2_UINT: packed channels share a dword.
        assert!(twin(&uav(words(25, 0, 4, 0, false))).is_none());
        // R16_FLOAT: one channel of two bytes.
        assert!(twin(&uav(words(54, 0, 4, 0, false))).is_none());
        // A structured view, a raw one, and a typeless format.
        assert!(twin(&uav(words(0, 0, 4, 16, false))).is_none());
        assert!(twin(&uav(words(39, 0, 4, 0, true))).is_none());
        assert!(twin(&uav(words(39, 0, 4, 0, false))).is_none());
        // A shader resource view: nothing stores through it.
        assert!(twin(&View::Shader(0x1000, Some(words(16, 0, 4, 0, false)))).is_none());
        // A view of a texture.
        let mut texture = words(28, 0, 4, 0, false);
        texture[1] = 4;
        assert!(twin(&uav(texture)).is_none());
        // Not a buffer's description at all.
        assert!(twin(&View::Unordered(0x1000, 0, None)).is_none());
    }

    /// A first element no dword count reaches is no view: refused rather
    /// than wrapped into another one.
    #[test]
    fn an_element_past_the_dwords_a_buffer_has_is_refused() {
        assert!(twin(&uav(words(2, u64::MAX, 4, 0, false))).is_none());
        assert!(twin(&uav(words(2, 1 << 62, 4, 0, false))).is_none(), "four channels of it wrap 64 bits");
        // A large first element that stays inside them is a view.
        let large = twin(&uav(words(16, 1 << 40, 4, 0, false))).expect("a large first element in range");
        assert_eq!(raw_parts(&large), (1 << 41, 8, DXGI_FORMAT_R32_TYPELESS.0 as u32, true));
    }
}
