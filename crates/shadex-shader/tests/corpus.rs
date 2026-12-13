//! The title's own programs: the ones a run really made, translated on every
//! `cargo test`, and the whole recorded corpus when it is offered.
//!
//! `tests/fixtures/reales/*.shader` are containers taken from a run's
//! `cache/pipelines/created-shaders.bin` ([`crate`'s pipeline recorder):
//! GFX10 programs the title created, among them the ones that the typed
//! buffer regression (`260a45f`: a typed access at element 0 was taken for
//! one at an offset, and the translation refused it) left without a
//! translation, and whose pipelines' draws were then dropped. Every one of
//! them translates on a few milliseconds, so the test is cheap and runs
//! always: a future change to the translator that refuses a program the
//! title really makes fails here, without a run of the game.
//!
//! `SHADEX_CORPUS` names a `created-shaders.bin`: every container in it is
//! translated, which is minutes and hundreds of megabytes, so the test is
//! `#[ignore]`d and run by hand (`-- --ignored --nocapture`):
//!
//! ```text
//! SHADEX_CORPUS=<...>\cache\pipelines\created-shaders.bin \
//!   cargo test --release -p shadex-shader --test corpus -- --ignored --nocapture
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The tag a `created-shaders.bin` begins with (`pipeline::created`,
/// `SHADERS_TAG`): each container follows behind its `u32` length.
const SHADERS_TAG: &[u8; 8] = b"VICPSHD1";

/// The containers in `bytes`, by the 16 hex digits a run names them with
/// (`blake3(container)[..16]`, `pipeline::created::visit_shaders`), in the
/// file's order.
fn containers(bytes: &[u8]) -> Vec<(String, &[u8])> {
    let mut out = Vec::new();
    if !bytes.starts_with(SHADERS_TAG) {
        return out;
    }
    let mut at = SHADERS_TAG.len();
    while at + 4 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize;
        at += 4;
        let Some(container) = bytes.get(at..at + len) else {
            // A torn last record: the run that wrote it was cut short.
            break;
        };
        out.push((blake3::hash(container).to_hex()[..16].to_owned(), container));
        at += len;
    }
    out
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reales")
}

/// A container that does not translate names itself and the refusal.
fn translate_or_panic(name: &str, container: &[u8]) {
    if let Err(e) = shadex_shader::emit::translate(container) {
        panic!("{name}: {e}");
    }
}

/// The real containers in the fixtures, every one of them translated.
#[test]
fn the_titles_own_programs_translate() {
    let dir = fixtures();
    let mut read = 0;
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.expect("a fixture").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "shader"))
        .collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().expect("a name").to_string_lossy().into_owned();
        let container = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        translate_or_panic(&name, &container);
        read += 1;
    }
    assert!(read > 0, "no fixtures in {}: the corpus test would pass on nothing", dir.display());
}

/// Every container of a recorded run translates. `SHADEX_CORPUS_WANT`, a
/// file of 16-digit hashes, and `SHADEX_CORPUS_OUT`, a folder: the named
/// containers are written there instead, to become fixtures.
#[test]
#[ignore = "a whole recorded corpus: hundreds of megabytes and minutes (SHADEX_CORPUS)"]
fn the_recorded_corpus_translates() {
    let Ok(path) = std::env::var("SHADEX_CORPUS") else {
        eprintln!("SHADEX_CORPUS unset: nothing to translate");
        return;
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let all = containers(&bytes);
    eprintln!("corpus: {} containers in {path}", all.len());

    let want: Option<Vec<String>> = std::env::var("SHADEX_CORPUS_WANT").ok().map(|path| {
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{path}: {e}"))
            .lines()
            .map(|line| line.trim().to_owned())
            .filter(|line| line.len() == 16)
            .collect()
    });
    if let (Some(want), Ok(out)) = (&want, std::env::var("SHADEX_CORPUS_OUT")) {
        let out = Path::new(&out);
        std::fs::create_dir_all(out).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
        let mut written = 0;
        for hash in want {
            let Some((_, container)) = all.iter().find(|(name, _)| name == hash) else {
                eprintln!("{hash}: not in the corpus");
                continue;
            };
            let path = out.join(format!("{hash}.shader"));
            std::fs::write(&path, container).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            written += 1;
        }
        eprintln!("wrote {written} of {} wanted containers to {}", want.len(), out.display());
        return;
    }

    let mut refusals: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (name, container) in &all {
        // The first line of a refusal, without the container's own offsets:
        // that is what a change of the translator shifts.
        if let Err(e) = shadex_shader::emit::translate(container) {
            let text = e.to_string();
            let kind = text.split("0x").next().unwrap_or(&text).trim().to_owned();
            refusals.entry(kind).or_default().push(name);
        }
    }
    let refused: usize = refusals.values().map(Vec::len).sum();
    eprintln!("translated {} with {refused} refusals", all.len() - refused);
    for (kind, names) in &refusals {
        eprintln!("  {kind}: {} ({})", names.len(), names.iter().take(3).copied().collect::<Vec<_>>().join(", "));
    }
    assert_eq!(refused, 0, "programs the title made that the translator refuses");
}
