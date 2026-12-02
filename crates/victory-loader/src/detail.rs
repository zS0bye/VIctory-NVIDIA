//! The title's level-of-detail and culling settings, overridden at load
//! (`VICTORY_LOD_SCALE`, `VICTORY_SMALL_CULL`, `VICTORY_VEHICLE_LOD_BIAS`;
//! each off without it): fewer and cheaper draws for the submitting thread
//! and the card.
//!
//! The title reads them from its own settings (`advancedGraphics`:
//! `lodScale`, `smallCullThreshold`, `vehicleLodBias`). The places in
//! `CSettingsManager::ApplySettings` (+0x22434a0, game_scarlett_master.exe
//! 1.0.2.1) that copy each value from the live settings into the global the
//! engine reads are made to store the value asked for instead. Each place is
//! compared first, by the length and BLAKE3 hash of its bytes as
//! [`crate::frame_rate`] does (no title bytes in the tree), and left alone,
//! said so, if it differs.
//!
//! Ported from lobomfz/VIctory-xmem (`crates/victory-loader/src/detail.rs`);
//! the places and globals are ToLIManl/VIctory-Hydra's (ecbd78be7, "Stage
//! 14"). What Hydra measured (RTX 3060, Ryzen 5 5600X, 1080p at 0.667
//! scale; self-reported, one PC, with other changes in the same step): world
//! draws 4,069 -> 2,674 a frame at 0.35 / 2.5 / 0.5, and the median 17.4 ->
//! 21.7 fps. trustno1-coder/VIctory-NVIDIA#446 measured the settings file
//! route (RTX 3060, `lodScale` 1.0 -> 0.6, `grassLod` 0.8 -> 0.4 and three
//! effects off): 5,945 draws / 172 ms -> 4,212 / 125 ms at one spot.
//!
//! The title does not leave the scale there: its LOD start-up (+0x1df5040)
//! stores 1.0 into it later, some 40 s into a run, while the distance made
//! of it stays. So [`apply_asked`] also keeps the globals at what was asked
//! for the rest of the run ([`hold`]).
//!
//! What the picture loses: `lodScale` sets the distance to which the
//! detailed models are drawn, `clamp(lodScale, 0, 1) * 950 + 50` metres
//! (1.0 as shipped, 1,000 m; 0.35 is 382 m), so lower-detail models and their
//! pop come nearer. `smallCullThreshold` (1.0 as shipped) culls small objects
//! sooner the higher it is. `vehicleLodBias` (0.0) picks lower vehicle models
//! the higher it is.

/// The global the engine reads the world LOD scale from; written at
/// [`LOD_SCALE`], then turned into a distance (`clamp(s, 0, 1) * 950 + 50`
/// into [`LOD_METRES_GLOBAL`]) by the call that follows it, from `xmm0`.
pub const LOD_SCALE_GLOBAL: usize = 0xa15e200;
/// The distance detailed models reach, in metres, made of it.
pub const LOD_METRES_GLOBAL: usize = 0x6b520b0;
/// The small-object cull threshold's global.
pub const SMALL_CULL_GLOBAL: usize = 0x684984c;
/// The vehicle LOD bias's global, stored by its setter (+0x5eef340), which
/// [`VEHICLE_LOD_BIAS`] calls.
pub const VEHICLE_LOD_BIAS_GLOBAL: usize = 0x8fe0850;

/// A place to change: its offset in the image, what it is, and the length
/// and BLAKE3 hash (hex) of the bytes there, compared first.
#[derive(Clone, Copy)]
pub struct Site {
    pub at: usize,
    pub what: &'static str,
    pub len: usize,
    pub hash: &'static str,
}

/// +0x224360a: `vmovss xmm0, [rsi+0xd4]` (the settings' `lodScale`) ;
/// `vmovss [+0xa15e200], xmm0`.
pub const LOD_SCALE: Site = Site {
    at: 0x224360a,
    what: "world LOD scale",
    len: 16,
    hash: "c2ece5fdb8bc433a1b08c9d087d91c06f4ec1e5b3ea6e19f43d507306538acbb",
};

/// +0x2243651: `vmovss xmm0, [rsi+0x10c]` (`smallCullThreshold`) ;
/// `vmovss [+0x684984c], xmm0`.
pub const SMALL_CULL: Site = Site {
    at: 0x2243651,
    what: "small-object cull threshold",
    len: 16,
    hash: "55595c4229f8f21a8feea4eb653b05d088e3fd84711c6df4f54bada883b05871",
};

/// +0x2243720: `vmovss xmm0, [rsi+0x184]` (`vehicleLodBias`) ; `call
/// +0x5eef340`.
pub const VEHICLE_LOD_BIAS: Site = Site {
    at: 0x2243720,
    what: "vehicle LOD bias",
    len: 13,
    hash: "1e2d98e1dfae6dbd60a9855c513e995ce4f72d756ae5d824c4dc31b744996a8c",
};

/// `rel32` from the end of an instruction at image offset `next` to `to`.
fn rel(to: usize, next: usize) -> [u8; 4] {
    ((to as i64 - next as i64) as i32).to_le_bytes()
}

/// What goes at [`LOD_SCALE`] (16 bytes): `mov eax, scale ; mov
/// [+0xa15e200], eax ; vmovd xmm0, eax ; nop`, so the call after it is
/// handed the same value in `xmm0`.
pub fn lod_scale_code(scale: f32) -> Vec<u8> {
    let mut c = vec![0xb8];
    c.extend(scale.to_bits().to_le_bytes());
    c.extend([0x89, 0x05]);
    c.extend(rel(LOD_SCALE_GLOBAL, LOD_SCALE.at + c.len() + 4));
    c.extend([0xc5, 0xf9, 0x6e, 0xc0, 0x90]);
    c
}

/// `mov dword [rip+d], value` storing to `global` from an instruction at
/// `at`, padded with `nop` to `len` bytes.
fn store_code(at: usize, global: usize, value: f32, len: usize) -> Vec<u8> {
    let mut c = vec![0xc7, 0x05];
    // (The displacement counts from the end of the instruction, past its
    // four bytes of value.)
    c.extend(rel(global, at + c.len() + 8));
    c.extend(value.to_bits().to_le_bytes());
    c.resize(len, 0x90);
    c
}

/// What goes at [`SMALL_CULL`] (16 bytes): the threshold stored to its
/// global.
pub fn small_cull_code(threshold: f32) -> Vec<u8> {
    store_code(SMALL_CULL.at, SMALL_CULL_GLOBAL, threshold, SMALL_CULL.len)
}

/// What goes at [`VEHICLE_LOD_BIAS`] (13 bytes): the bias stored to the
/// global its setter writes, the setter not called.
pub fn vehicle_lod_bias_code(bias: f32) -> Vec<u8> {
    store_code(VEHICLE_LOD_BIAS.at, VEHICLE_LOD_BIAS_GLOBAL, bias, VEHICLE_LOD_BIAS.len)
}

fn is_off(spec: &str) -> bool {
    let s = spec.trim();
    s.is_empty() || s == "0" || s.eq_ignore_ascii_case("off")
}

/// A number in `range`; empty, `0` or `off` is `None` (the title's own
/// value), as is anything else.
pub fn parse(spec: &str, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    if is_off(spec) {
        return None;
    }
    spec.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v != 0.0 && range.contains(v))
}

/// The switch `var` in `range`; unset is `None`, and a value outside it is
/// said and is `None` too.
fn asked(var: &str, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    let spec = std::env::var(var).ok()?;
    let value = parse(&spec, range.clone());
    if value.is_none() && !is_off(&spec) {
        tracing::warn!(
            switch = var,
            value = spec,
            "detail: expected {} to {}, or 0/off for the title's own",
            range.start(),
            range.end()
        );
    }
    value
}

/// `VICTORY_LOD_SCALE=<s>`, 0.05 to 1.0 (Hydra's preset: 0.35, then 0.25).
pub fn asked_lod_scale() -> Option<f32> {
    asked("VICTORY_LOD_SCALE", 0.05..=1.0)
}

/// `VICTORY_SMALL_CULL=<t>`, 0.25 to 16 (the title's own 1.0; Hydra's
/// preset: 2.5, then 3.5).
pub fn asked_small_cull() -> Option<f32> {
    asked("VICTORY_SMALL_CULL", 0.25..=16.0)
}

/// `VICTORY_VEHICLE_LOD_BIAS=<b>`, -2 to 4 (the title's own 0.0; Hydra's
/// preset: 0.5, then 1.5).
pub fn asked_vehicle_lod_bias() -> Option<f32> {
    asked("VICTORY_VEHICLE_LOD_BIAS", -2.0..=4.0)
}

/// What became of a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Patched {
    Done,
    /// Its bytes are not the ones expected: left alone.
    Differs,
    Failed(&'static str),
}

/// Writes `code` at `site` if its bytes are the expected ones.
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its
/// code yet.
#[cfg(windows)]
unsafe fn write(base: usize, size: usize, site: &Site, code: &[u8]) -> Patched {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    if code.len() != site.len || site.at.checked_add(site.len).is_none_or(|end| end > size) {
        return Patched::Failed("outside the image");
    }
    let at = base + site.at;
    // SAFETY: inside the mapped image (checked above), the caller's promise.
    let bytes = unsafe { std::slice::from_raw_parts(at as *const u8, site.len) };
    if blake3::hash(bytes).to_hex().as_str() != site.hash {
        return Patched::Differs;
    }
    let mut old = 0;
    // SAFETY: the place is inside the image and no code runs yet; the
    // protection is put back below.
    if unsafe { VirtualProtect(at as *const _, code.len(), PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return Patched::Failed("Windows would not make it writable");
    }
    // SAFETY: writable now, and nothing executes it yet.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
        if FlushInstructionCache(GetCurrentProcess(), at as *const _, code.len()) == 0 {
            tracing::warn!(offset = site.at, "detail: instruction cache flush failed");
        }
    }
    let mut was = 0;
    // SAFETY: as above, the protection it had.
    if unsafe { VirtualProtect(at as *const _, code.len(), old, &mut was) } == 0 {
        tracing::warn!(offset = site.at, "detail: original page protection could not be restored");
    }
    Patched::Done
}

/// Keeps `held` (globals by their offsets, and their values) at those values:
/// looked at twice a second, put back if the title stored another, and said
/// the first times.
#[cfg(windows)]
fn hold(base: usize, held: Vec<(usize, f32)>) {
    let spawned = std::thread::Builder::new().name("victory-lod".into()).spawn(move || {
        let mut said = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            for &(offset, value) in &held {
                let at = (base + offset) as *mut u32;
                // SAFETY: an aligned global in the data of the title's image,
                // which stays mapped; the title reads and writes it with plain
                // 32-bit loads and stores as well.
                let was = f32::from_bits(unsafe { at.read_volatile() });
                if was == value {
                    continue;
                }
                // SAFETY: as above.
                unsafe { at.write_volatile(value.to_bits()) };
                if said < 16 {
                    said += 1;
                    tracing::info!(global = format_args!("{offset:#x}"), was, now = value, "detail: put back to what was asked");
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "detail: no thread to keep the values asked for");
    }
}

/// Applies what the switches ask for, and keeps it so ([`hold`]); a line
/// each in the log and on standard output.
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its
/// code yet.
#[cfg(windows)]
pub unsafe fn apply_asked(base: usize, size: usize) {
    let mut asked: Vec<(&'static Site, Vec<u8>, String, Vec<(usize, f32)>)> = Vec::new();
    if let Some(s) = asked_lod_scale() {
        let metres = s.clamp(0.0, 1.0) * 950.0 + 50.0;
        asked.push((&LOD_SCALE, lod_scale_code(s), format!("{s} ({metres:.0} m)"), vec![(LOD_SCALE_GLOBAL, s), (LOD_METRES_GLOBAL, metres)]));
    }
    if let Some(t) = asked_small_cull() {
        asked.push((&SMALL_CULL, small_cull_code(t), format!("{t}"), vec![(SMALL_CULL_GLOBAL, t)]));
    }
    if let Some(b) = asked_vehicle_lod_bias() {
        asked.push((&VEHICLE_LOD_BIAS, vehicle_lod_bias_code(b), format!("{b}"), vec![(VEHICLE_LOD_BIAS_GLOBAL, b)]));
    }
    let mut held = Vec::new();
    for (site, code, value, globals) in asked {
        // SAFETY: the caller's promise.
        let done = unsafe { write(base, size, site, &code) };
        let offset = format!("{:#x}", site.at);
        match done {
            Patched::Done => tracing::info!(site = %offset, what = site.what, value, "detail: patched"),
            Patched::Differs => tracing::warn!(site = %offset, what = site.what, "detail: not patched, the title's bytes there are not the ones expected (another build?)"),
            Patched::Failed(why) => tracing::warn!(site = %offset, what = site.what, why, "detail: not patched"),
        }
        println!("detail         {} ({value}) at title+{offset}: {done:?}", site.what);
        // (Only in the build whose code writes these globals.)
        if done == Patched::Done {
            held.extend(globals);
        }
    }
    if !held.is_empty() {
        hold(base, held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the `rel32` ending at `end` of `code` placed at `at` points.
    fn target(at: usize, code: &[u8], end: usize) -> usize {
        (at as i64 + end as i64 + i64::from(i32::from_le_bytes(code[end - 4..end].try_into().unwrap()))) as usize
    }

    #[test]
    fn the_codes_store_the_value_where_the_title_did() {
        let lod = lod_scale_code(0.35);
        assert_eq!(lod.len(), LOD_SCALE.len);
        assert_eq!(lod[0], 0xb8);
        assert_eq!(f32::from_bits(u32::from_le_bytes(lod[1..5].try_into().unwrap())), 0.35);
        assert_eq!(lod[5..7], [0x89, 0x05]);
        assert_eq!(target(LOD_SCALE.at, &lod, 11), LOD_SCALE_GLOBAL);
        assert_eq!(lod[11..], [0xc5, 0xf9, 0x6e, 0xc0, 0x90], "vmovd xmm0, eax ; nop");

        for (site, global, code) in [
            (&SMALL_CULL, SMALL_CULL_GLOBAL, small_cull_code(2.5)),
            (&VEHICLE_LOD_BIAS, VEHICLE_LOD_BIAS_GLOBAL, vehicle_lod_bias_code(-0.5)),
        ] {
            assert_eq!(code.len(), site.len);
            assert_eq!(code[..2], [0xc7, 0x05], "mov dword [rip+d], imm32");
            // The displacement counts from the end of the 10-byte instruction.
            let disp = i32::from_le_bytes(code[2..6].try_into().unwrap());
            assert_eq!((site.at as i64 + 10 + i64::from(disp)) as usize, global);
            assert!(code[10..].iter().all(|&b| b == 0x90));
        }
        assert_eq!(f32::from_bits(u32::from_le_bytes(small_cull_code(2.5)[6..10].try_into().unwrap())), 2.5);
        assert_eq!(f32::from_bits(u32::from_le_bytes(vehicle_lod_bias_code(-0.5)[6..10].try_into().unwrap())), -0.5);
    }

    // The places lie in `ApplySettings` (+0x22434a0), in order.
    const _: () = assert!(LOD_SCALE.at < SMALL_CULL.at && SMALL_CULL.at < VEHICLE_LOD_BIAS.at);
    const _: () = assert!(LOD_SCALE.at > 0x22434a0 && VEHICLE_LOD_BIAS.at - 0x22434a0 < 0x400);

    #[test]
    fn the_places_have_whole_hashes() {
        for site in [LOD_SCALE, SMALL_CULL, VEHICLE_LOD_BIAS] {
            assert_eq!(site.hash.len(), 64);
        }
    }

    #[test]
    fn switches_parse() {
        assert_eq!(parse("0.35", 0.05..=1.0), Some(0.35));
        assert_eq!(parse(" 1 ", 0.05..=1.0), Some(1.0));
        assert_eq!(parse("0", 0.05..=1.0), None);
        assert_eq!(parse("off", 0.05..=1.0), None);
        assert_eq!(parse("", 0.05..=1.0), None);
        assert_eq!(parse("1.5", 0.05..=1.0), None);
        assert_eq!(parse("0.01", 0.05..=1.0), None);
        assert_eq!(parse("nan", 0.05..=1.0), None);
        assert_eq!(parse("-0.5", -2.0..=4.0), Some(-0.5));
        assert_eq!(parse("3.5", 0.25..=16.0), Some(3.5));
    }
}
