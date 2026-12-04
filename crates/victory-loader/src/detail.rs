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
//!
//! The shadow, volumetric, tree, foliage, tessellation and world-distance
//! switches below come from lobomfz/VIctory-xmem 95966c7 (places checked on
//! their own in ToLIManl/VIctory-Hydra's `engine.rs`): `VICTORY_LOW_SHADOWS`,
//! `VICTORY_SHADOW_CASCADES`, `VICTORY_SHADOW_DIST`, `VICTORY_GRASS_SHADOWS`,
//! `VICTORY_SHADOW_EXTRAS`, `VICTORY_LOW_VOLUMETRIC`,
//! `VICTORY_VOLUMETRIC_QUALITY`, `VICTORY_TREE_TESS`, `VICTORY_TREE_QUALITY`,
//! `VICTORY_FOLIAGE_TIER`, `VICTORY_TESS_LOW`, `VICTORY_ITER_TIER`,
//! `VICTORY_WORLD_DIST_SCALE`. xmem keeps the title's bytes of each place in
//! its source; here only their hashes are, and the change is made over the
//! bytes read from the image once their hash is the expected one ([`Edit`]):
//! what the tree holds is the values written, never what they replace. Each
//! place's hash was taken from game_scarlett_master.exe 1.0.2.1 and matched
//! xmem's bytes at all 16 (2026-12-04). No fork measured these one by one;
//! xmem's `low` and `potato` presets use them for 8 to 12 GB cards.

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

/// +0x1ce8bb0: `GetShadowMapResolution`: `mov esi, 1024`, then the tier's entry of `[1536, 1280, 2048, 4096]` when the tier (`edx`) is at most 3.
pub const SHADOW_RES: Site = Site {
    at: 0x1ce8bb0,
    what: "shadow map resolution",
    len: 35,
    hash: "1b62f7f95aa09a7b003f6db7b2a06fa8048a1f755febd67ee5574f24d39ae3b9",
};

/// +0x5705b63: `mov dword [rip+d], 4`: the active shadow cascades.
pub const SHADOW_CASCADE_COUNT: Site = Site {
    at: 0x5705b63,
    what: "shadow cascade count",
    len: 10,
    hash: "cf9a3be4f2a53c6b1a474bed4c276e1ca300b1b181576efc6c941c291de18c0d",
};

/// +0x5ad09fd: `vmovss xmm0, [rsi+0x1c4]`: the extended shadow distance.
pub const SHADOW_DIST_EXT: Site = Site {
    at: 0x5ad09fd,
    what: "extended shadow distance",
    len: 8,
    hash: "a67e77be851ac9f933391f899f33c8b9edeea1c727e3cfe5d45b6e1de35acbf3",
};

/// +0x5ad0a66: `vmovss xmm0, [rsi+0xbc]`: the four cascades' distance scale.
pub const SHADOW_DIST_CASCADES: Site = Site {
    at: 0x5ad0a66,
    what: "4-cascade shadow distance",
    len: 8,
    hash: "3302b86c402c9e5708346b0c9a257fb29925d493ccc218702034cbba350abeed",
};

/// +0x22436f4: `mov ecx, [rsi+0x154]` (`shadowGrassShadows`) ; `call`.
pub const SHADOW_GRASS_CALL: Site = Site {
    at: 0x22436f4,
    what: "grass shadows quality",
    len: 11,
    hash: "6de2e987e88f7c27161ef972fe6dda3e47b8cba6991013d79665472bdf4cefd1",
};

/// +0x5ad0a73: `mov cl, [rsi+0x150]` ; `call` ; store ; `xor r9d, r9d` ; `mov al, [rsi+0x159]` ; store: alpha-tinted and particle shadows.
pub const SHADOW_ALPHA_PARTICLE: Site = Site {
    at: 0x5ad0a73,
    what: "alpha-tinted and particle shadows",
    len: 32,
    hash: "084914139665bf34d3e52ba7403169d5c553ded5c8a33ba9e8e47de445e7950a",
};

/// +0x1c9bea0: The volumetric and reflection map's size setter: 256 px and 8 levels from a `setg al` at +16, 128 px and 7 without it.
pub const VOLUMETRIC_RES: Site = Site {
    at: 0x1c9bea0,
    what: "volumetric and reflection map resolution",
    len: 46,
    hash: "58e483c6b343a77c0c1d6351442259ed1d1c5521a66e25b29cf8d2e8652fe9ba",
};

/// +0x22436c7: `mov ecx, [rsi+0x194]` (`volumetricsRaymarchQuality`) ; `vzeroupper` ; `call`.
pub const VOL_RAYMARCH_CALL: Site = Site {
    at: 0x22436c7,
    what: "volumetrics raymarch quality",
    len: 14,
    hash: "ec61f875144cf61f7e8e8a96169c0aff3c3cbec4d8829dea2ddd2b948b7d3d7e",
};

/// +0x22436d5: `mov ecx, [rsi+0x190]` (`volumetricsLightingQuality`) ; `call`.
pub const VOL_LIGHT_CALL: Site = Site {
    at: 0x22436d5,
    what: "volumetrics lighting quality",
    len: 11,
    hash: "6edc7e49f95c164c07cfc19e45f1cd7a926ed4553c4509a1bf53b679fc318658",
};

/// +0x22436e9: `mov cl, [rsi+0x17c]` (`treeTessellationEnabled`) ; `call`.
pub const TREE_TESS_CALL: Site = Site {
    at: 0x22436e9,
    what: "tree tessellation",
    len: 11,
    hash: "2fe7a5c0d99dda04d8b3358887cffbae0ec66191eadd04522b7f6c621b5ea3d0",
};

/// +0x22436ff: `mov ecx, [rsi+0x178]` (`treeQuality`) ; `call`.
pub const TREE_QUAL_1_CALL: Site = Site {
    at: 0x22436ff,
    what: "tree quality (first)",
    len: 11,
    hash: "20556962e8b77d89f2539c0ec87dae45c2a2c283a51caca5398e0d006833100c",
};

/// +0x224370a: `mov ecx, [rsi+0x180]` (foliage distance tier) ; `call`.
pub const FOLIAGE_LOD_TIER: Site = Site {
    at: 0x224370a,
    what: "foliage distance tier",
    len: 11,
    hash: "a710c9d419a57e6bc1c84382549e5c8a11f8e32745ec217b74268b5d6b9ba115",
};

/// +0x2243715: `mov ecx, [rsi+0x178]` (`treeQuality`) ; `call`.
pub const TREE_QUAL_2_CALL: Site = Site {
    at: 0x2243715,
    what: "tree quality (second)",
    len: 11,
    hash: "2dd8bf8c32cd1440beb1b16ea8adeecab66b14c86c4831f4628df3b36183a018",
};

/// +0x2243738: `mov ecx, [rsi+0x80]` (`tessellation`) ; `mov edx, [rsi+0xb8]` (`deepsurfaceQuality`) ; `call`.
pub const TESS_DEEPSURF_CALL: Site = Site {
    at: 0x2243738,
    what: "tessellation and deep-surface quality",
    len: 17,
    hash: "42fb4117e857e92d5327612897de8787d1f9a7494ad0b5f80b6f6440121da065",
};

/// +0x2243767: `mov ecx, [rsi+0x60]` ; `mov edx, [rsi+0xd0]` ; `call`: the iteration-count tier (100 to 120 iterations; 40 at tier 0).
pub const SUBSYSTEM_ITER_TIER: Site = Site {
    at: 0x2243767,
    what: "iteration-count tier",
    len: 14,
    hash: "b557672c29f5a3f56503c5ebf98f0f4405a810e97e3b5cce971dc9109d6df90c",
};

/// +0x4fd06cb: The three squared world LOD distances (LOD0 to LOD2) from the table at [`WORLD_LOD_TABLE`], each times `xmm0`, stored at `[rdi]`.
pub const WORLD_LOD_DIST_SCALE: Site = Site {
    at: 0x4fd06cb,
    what: "world LOD distance scale",
    len: 65,
    hash: "478927939230de048b43a462c49555bb5711b6b545be30743dc882a1e6353d8b",
};

/// The world LOD distances [`WORLD_LOD_DIST_SCALE`] reads (three `f32`).
pub const WORLD_LOD_TABLE: usize = 0x7453e24;

/// Every place, for the tests.
#[cfg(test)]
const ALL: [Site; 19] = [
    LOD_SCALE, SMALL_CULL, VEHICLE_LOD_BIAS, SHADOW_RES, SHADOW_CASCADE_COUNT, SHADOW_DIST_EXT,
    SHADOW_DIST_CASCADES, SHADOW_GRASS_CALL, SHADOW_ALPHA_PARTICLE, VOLUMETRIC_RES, VOL_RAYMARCH_CALL,
    VOL_LIGHT_CALL, TREE_TESS_CALL, TREE_QUAL_1_CALL, FOLIAGE_LOD_TIER, TREE_QUAL_2_CALL,
    TESS_DEEPSURF_CALL, SUBSYSTEM_ITER_TIER, WORLD_LOD_DIST_SCALE,
];

/// A change to a place: bytes put at offsets within it, over what the image
/// holds there (compared first by its hash). Only what is written is here.
pub type Edit = Vec<(usize, Vec<u8>)>;

/// The whole place replaced by `code`.
fn whole(code: Vec<u8>) -> Edit {
    vec![(0, code)]
}

/// `mov ecx, tier ; nop` over a 6-byte `mov ecx, [rsi+d]` before a call.
fn ecx_tier(tier: u32) -> Edit {
    let mut c = vec![0xb9];
    c.extend(tier.to_le_bytes());
    c.push(0x90);
    vec![(0, c)]
}

/// `mov cl, 0` and four `nop`s over a 6-byte `mov cl, [rsi+d]`.
const CL_ZERO: [u8; 6] = [0xb1, 0x00, 0x90, 0x90, 0x90, 0x90];

/// What goes at [`SHADOW_RES`] for a size in pixels: 512 and 768 replace the
/// 1024 it starts with and skip the table; 1024 skips it; 1280, 1536 and 2048
/// are the table's tiers 1, 0 and 2.
pub fn shadow_res_edit(px: u32) -> Option<Edit> {
    // `mov edx, tier` and then either `jmp` past the table read or the
    // `mov eax, edx` it starts with.
    let tier = |t: u32, skip: bool| {
        let mut c = vec![0xba];
        c.extend(t.to_le_bytes());
        c.extend(if skip { [0xeb, 0x0b] } else { [0x89, 0xd0] });
        (12, c)
    };
    let esi = |v: u32| {
        let mut c = vec![0xbe];
        c.extend(v.to_le_bytes());
        (7, c)
    };
    Some(match px {
        512 | 768 => vec![esi(px), tier(1, true)],
        1024 => vec![tier(1, true)],
        1280 => vec![tier(1, false)],
        1536 => vec![tier(0, false)],
        2048 => vec![tier(2, false)],
        _ => return None,
    })
}

/// What goes at [`WORLD_LOD_DIST_SCALE`] (65 bytes): the three distances
/// squared and times `xmm0` as before, and times `scale` squared.
pub fn world_dist_code(scale: f32) -> Vec<u8> {
    let at = WORLD_LOD_DIST_SCALE.at;
    let mut c = vec![0xb8];
    c.extend((scale * scale).to_bits().to_le_bytes()); // mov eax, scale²
    c.extend([0xc5, 0xf9, 0x6e, 0xc8]); // vmovd xmm1, eax
    c.extend([0xc5, 0xfa, 0x59, 0xc1]); // vmulss xmm0, xmm0, xmm1
    c.extend([0xc5, 0xf8, 0xc6, 0xc0, 0x00]); // vshufps xmm0, xmm0, xmm0, 0
    c.extend([0xc5, 0xf8, 0x10, 0x0d]); // vmovups xmm1, [rip+d]
    c.extend(rel(WORLD_LOD_TABLE, at + c.len() + 4));
    c.extend([0xc5, 0xf0, 0x59, 0xc9]); // vmulps xmm1, xmm1, xmm1
    c.extend([0xc5, 0xf0, 0x59, 0xc8]); // vmulps xmm1, xmm1, xmm0
    c.extend([0x48, 0x8b, 0x07]); // mov rax, [rdi]
    c.extend([0xc5, 0xf8, 0x13, 0x08]); // vmovlps [rax], xmm1
    c.extend([0xc4, 0xe3, 0x79, 0x17, 0x48, 0x08, 0x02]); // vextractps [rax+8], xmm1, 2
    c.resize(WORLD_LOD_DIST_SCALE.len, 0x90);
    c
}

/// The switch `var`, trimmed and lower case, if set.
fn spec(var: &str) -> Option<String> {
    std::env::var(var).ok().map(|s| s.trim().to_ascii_lowercase())
}

/// A tier of 0 to 3 by number or name.
fn tier(s: &str) -> Option<u32> {
    match s {
        "0" | "low" => Some(0),
        "1" | "med" => Some(1),
        "2" | "high" => Some(2),
        "3" | "ultra" => Some(3),
        _ => None,
    }
}

/// The places the quality switches ask for, with their edits and the value
/// said in the log.
pub fn asked_quality() -> Vec<(&'static Site, Edit, String)> {
    let mut asked: Vec<(&'static Site, Edit, String)> = Vec::new();
    let off = |s: &str| matches!(s, "0" | "off" | "low" | "false");
    if let Some(s) = spec("VICTORY_LOW_SHADOWS") {
        let px = match s.as_str() {
            "micro" => Some(512),
            "2" | "ultra" => Some(1024),
            "1" | "low" => Some(1280),
            "med" => Some(1536),
            "high" => Some(2048),
            n => n.parse().ok(),
        };
        match px.and_then(|px| shadow_res_edit(px).map(|e| (px, e))) {
            Some((px, e)) => asked.push((&SHADOW_RES, e, format!("{px} px"))),
            None => tracing::warn!(value = s, "detail: VICTORY_LOW_SHADOWS takes 512, 768, 1024, 1280, 1536 or 2048"),
        }
    }
    if let Some(n) = spec("VICTORY_SHADOW_CASCADES").and_then(|s| s.parse::<u32>().ok()).filter(|n| (1..=3).contains(n)) {
        asked.push((&SHADOW_CASCADE_COUNT, vec![(6, n.to_le_bytes().to_vec())], format!("{n}")));
    }
    if spec("VICTORY_SHADOW_DIST").is_some_and(|s| matches!(s.as_str(), "0" | "low" | "min" | "off")) {
        // vxorps xmm0, xmm0, xmm0 ; four nops.
        let zero = vec![0xc5, 0xf8, 0x57, 0xc0, 0x90, 0x90, 0x90, 0x90];
        asked.push((&SHADOW_DIST_EXT, whole(zero.clone()), "min".into()));
        asked.push((&SHADOW_DIST_CASCADES, whole(zero), "min".into()));
    }
    if spec("VICTORY_GRASS_SHADOWS").is_some_and(|s| off(&s)) {
        asked.push((&SHADOW_GRASS_CALL, ecx_tier(0), "off".into()));
    }
    if spec("VICTORY_SHADOW_EXTRAS").is_some_and(|s| off(&s)) {
        // mov cl, 0 ... and mov al, 0 at the second read.
        let edit = vec![(0, CL_ZERO.to_vec()), (20, vec![0xb0, 0x00, 0x90, 0x90, 0x90, 0x90])];
        asked.push((&SHADOW_ALPHA_PARTICLE, edit, "off".into()));
    }
    if spec("VICTORY_LOW_VOLUMETRIC").is_some_and(|s| matches!(s.as_str(), "1" | "on" | "low" | "128")) {
        asked.push((&VOLUMETRIC_RES, vec![(16, vec![0x90; 3])], "128 px, 7 levels".into()));
    }
    if let Some(t) = spec("VICTORY_VOLUMETRIC_QUALITY").as_deref().and_then(tier) {
        asked.push((&VOL_RAYMARCH_CALL, ecx_tier(t), format!("{t}")));
        asked.push((&VOL_LIGHT_CALL, ecx_tier(t), format!("{t}")));
    }
    if spec("VICTORY_TREE_TESS").is_some_and(|s| matches!(s.as_str(), "0" | "off" | "false")) {
        asked.push((&TREE_TESS_CALL, vec![(0, CL_ZERO.to_vec())], "off".into()));
    }
    if let Some(t) = spec("VICTORY_TREE_QUALITY").as_deref().and_then(tier) {
        asked.push((&TREE_QUAL_1_CALL, ecx_tier(t), format!("{t}")));
        asked.push((&TREE_QUAL_2_CALL, ecx_tier(t), format!("{t}")));
    }
    if spec("VICTORY_FOLIAGE_TIER").is_some_and(|s| matches!(s.as_str(), "0" | "low" | "off")) {
        asked.push((&FOLIAGE_LOD_TIER, ecx_tier(0), "0".into()));
    }
    if spec("VICTORY_TESS_LOW").is_some_and(|s| matches!(s.as_str(), "1" | "on" | "low" | "true")) {
        // mov ecx, 0 ; nop ; mov edx, 0 ; nop
        let edit = vec![(0, vec![0xb9, 0, 0, 0, 0, 0x90, 0xba, 0, 0, 0, 0, 0x90])];
        asked.push((&TESS_DEEPSURF_CALL, edit, "low".into()));
    }
    if spec("VICTORY_ITER_TIER").is_some_and(|s| matches!(s.as_str(), "0" | "low" | "off")) {
        // xor ecx, ecx ; xor edx, edx ; five nops
        let edit = vec![(0, vec![0x31, 0xc9, 0x31, 0xd2, 0x90, 0x90, 0x90, 0x90, 0x90])];
        asked.push((&SUBSYSTEM_ITER_TIER, edit, "0".into()));
    }
    if let Some(scale) = spec("VICTORY_WORLD_DIST_SCALE").and_then(|s| s.parse::<f32>().ok()).filter(|s| s.is_finite() && (0.05..1.0).contains(s)) {
        asked.push((&WORLD_LOD_DIST_SCALE, whole(world_dist_code(scale)), format!("{scale:.2}")));
    }
    asked
}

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

/// Makes `edit` at `site` if its bytes are the expected ones.
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its
/// code yet.
#[cfg(windows)]
unsafe fn write(base: usize, size: usize, site: &Site, edit: &Edit) -> Patched {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    if edit.iter().any(|(at, b)| at + b.len() > site.len) {
        return Patched::Failed("the change is longer than the place");
    }
    if site.at.checked_add(site.len).is_none_or(|end| end > size) {
        return Patched::Failed("outside the image");
    }
    let at = base + site.at;
    // SAFETY: inside the mapped image (checked above), the caller's promise.
    let bytes = unsafe { std::slice::from_raw_parts(at as *const u8, site.len) };
    if blake3::hash(bytes).to_hex().as_str() != site.hash {
        return Patched::Differs;
    }
    let mut code = bytes.to_vec();
    for (offset, b) in edit {
        code[*offset..offset + b.len()].copy_from_slice(b);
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
    let mut asked: Vec<(&'static Site, Edit, String, Vec<(usize, f32)>)> = Vec::new();
    if let Some(s) = asked_lod_scale() {
        let metres = s.clamp(0.0, 1.0) * 950.0 + 50.0;
        asked.push((&LOD_SCALE, whole(lod_scale_code(s)), format!("{s} ({metres:.0} m)"), vec![(LOD_SCALE_GLOBAL, s), (LOD_METRES_GLOBAL, metres)]));
    }
    if let Some(t) = asked_small_cull() {
        asked.push((&SMALL_CULL, whole(small_cull_code(t)), format!("{t}"), vec![(SMALL_CULL_GLOBAL, t)]));
    }
    if let Some(b) = asked_vehicle_lod_bias() {
        asked.push((&VEHICLE_LOD_BIAS, whole(vehicle_lod_bias_code(b)), format!("{b}"), vec![(VEHICLE_LOD_BIAS_GLOBAL, b)]));
    }
    asked.extend(asked_quality().into_iter().map(|(site, edit, value)| (site, edit, value, Vec::new())));
    let mut held = Vec::new();
    for (site, edit, value, globals) in asked {
        // SAFETY: the caller's promise.
        let done = unsafe { write(base, size, site, &edit) };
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
        for site in ALL {
            assert_eq!(site.hash.len(), 64);
            assert!(site.hash.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn the_places_do_not_overlap() {
        let mut spans: Vec<(usize, usize)> = ALL.iter().map(|s| (s.at, s.at + s.len)).collect();
        spans.sort();
        assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "{spans:x?}");
    }

    #[test]
    fn the_edits_fit_their_places() {
        for px in [512, 768, 1024, 1280, 1536, 2048] {
            let e = shadow_res_edit(px).unwrap();
            assert!(e.iter().all(|(at, b)| at + b.len() <= SHADOW_RES.len));
        }
        assert!(shadow_res_edit(1000).is_none());
        let w = world_dist_code(0.5);
        assert_eq!(w.len(), WORLD_LOD_DIST_SCALE.len);
        assert_eq!(f32::from_bits(u32::from_le_bytes(w[1..5].try_into().unwrap())), 0.25);
        // The table read's displacement counts from the end of `vmovups`.
        assert_eq!(target(WORLD_LOD_DIST_SCALE.at, &w, 26), WORLD_LOD_TABLE);
        assert_eq!(ecx_tier(2), vec![(0, vec![0xb9, 2, 0, 0, 0, 0x90])]);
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
