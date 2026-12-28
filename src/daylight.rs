//! The light over the painted landscape, from the clock on the wall.
//!
//! Six phases are painted by hand. Every minute between them is a smooth mix of
//! its two neighbours, so the picture never jumps, not even at midnight. Each
//! background sees the same day in the colors of its own place.
use crate::preferences::Scene;
use serde::Serialize;

pub const DAY: f32 = 24.0 * 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Dawn,
    Morning,
    Afternoon,
    Golden,
    Dusk,
    Night,
}

type Rgb = [f32; 3];

const fn rgb(hex: u32) -> Rgb {
    [
        ((hex >> 16) & 255) as f32,
        ((hex >> 8) & 255) as f32,
        (hex & 255) as f32,
    ]
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

fn hex(c: Rgb) -> String {
    let [r, g, b] = c.map(|v| v.round().clamp(0.0, 255.0) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// What a place changes about a phase: its sky, the air in front of its hills,
/// its shadows and its water.
struct Air {
    sky: [Rgb; 5],
    haze: Rgb,
    deep: Rgb,
    water: Rgb,
    /// Light and shaded side of a cloud.
    cloud: [Rgb; 2],
}

/// Everything a phase decides. Colors run from the top of the sky to the horizon.
#[derive(Clone, Copy)]
struct Look {
    sky: [Rgb; 5],
    haze: Rgb,
    deep: Rgb,
    water: Rgb,
    sun: Rgb,
    disc: [Rgb; 2],
    glow: Rgb,
    cloud: [Rgb; 2],
    bark: Rgb,
    bloom: [Rgb; 5],
    /// What lies over the blossom, and how much of it.
    shade: Rgb,
    /// Strengths from 0 to 1: glow, clouds, shade, daylight, stars, fireflies, petals, birds.
    much: [f32; 8],
}

const BLOOM: [Rgb; 5] = [
    rgb(0xcf7089),
    rgb(0xe795a6),
    rgb(0xf4b5bf),
    rgb(0xfbd2d5),
    rgb(0xfff0ec),
];

const fn look(phase: Phase) -> Look {
    match phase {
        Phase::Dawn => Look {
            sky: [
                rgb(0x56699f),
                rgb(0x8d8fc2),
                rgb(0xd5a9c4),
                rgb(0xf7c0ab),
                rgb(0xffe0b4),
            ],
            haze: rgb(0xe3b7bd),
            deep: rgb(0x40406a),
            water: rgb(0xffe6cf),
            sun: rgb(0xfff0d6),
            disc: [rgb(0xfff4dc), rgb(0xffc9a0)],
            glow: rgb(0xffcfa6),
            cloud: [rgb(0xffe3d6), rgb(0xb79ac4)],
            bark: rgb(0x453048),
            bloom: BLOOM,
            shade: rgb(0x5b4a8c),
            much: [0.6, 0.85, 0.2, 0.62, 0.12, 0.0, 0.6, 0.35],
        },
        Phase::Morning => Look {
            sky: [
                rgb(0x5b9fdb),
                rgb(0x8cc3ea),
                rgb(0xbbdef1),
                rgb(0xdfeeea),
                rgb(0xfbf1d8),
            ],
            haze: rgb(0xbcd6de),
            deep: rgb(0x3c6260),
            water: rgb(0xf3fbff),
            sun: rgb(0xfffbe9),
            disc: [rgb(0xffffff), rgb(0xfff3cc)],
            glow: rgb(0xfff3cf),
            cloud: [rgb(0xffffff), rgb(0xb5cde0)],
            bark: rgb(0x4a3438),
            bloom: BLOOM,
            shade: rgb(0xffffff),
            much: [0.55, 0.9, 0.0, 0.95, 0.0, 0.0, 1.0, 0.7],
        },
        Phase::Afternoon => Look {
            sky: [
                rgb(0x3d8bd3),
                rgb(0x6cafe4),
                rgb(0x9fcfee),
                rgb(0xcbe6ef),
                rgb(0xeaf3e4),
            ],
            haze: rgb(0xaccfda),
            deep: rgb(0x315c50),
            water: rgb(0xf5fcff),
            sun: rgb(0xfffdf2),
            disc: [rgb(0xffffff), rgb(0xfffae0)],
            glow: rgb(0xfffbe6),
            cloud: [rgb(0xffffff), rgb(0xa3c2dc)],
            bark: rgb(0x4a3438),
            bloom: BLOOM,
            shade: rgb(0xffffff),
            much: [0.4, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.6],
        },
        Phase::Golden => Look {
            sky: [
                rgb(0x6f7bb4),
                rgb(0xb28cb2),
                rgb(0xf0a48c),
                rgb(0xff9d66),
                rgb(0xffc877),
            ],
            haze: rgb(0xf0a583),
            deep: rgb(0x55395a),
            water: rgb(0xffe3bd),
            sun: rgb(0xfff0cf),
            disc: [rgb(0xfff2d2), rgb(0xffb35e)],
            glow: rgb(0xffc06e),
            cloud: [rgb(0xffdcae), rgb(0xc47f9c)],
            bark: rgb(0x43273a),
            bloom: BLOOM,
            shade: rgb(0xff8a4c),
            much: [0.75, 0.95, 0.14, 0.78, 0.0, 0.0, 1.0, 1.0],
        },
        Phase::Dusk => Look {
            sky: [
                rgb(0x141a3e),
                rgb(0x2c2a58),
                rgb(0x5f3b6c),
                rgb(0xae5557),
                rgb(0xea9362),
            ],
            haze: rgb(0xb0706f),
            deep: rgb(0x1b1c3a),
            water: rgb(0xffb27a),
            sun: rgb(0xffd9a0),
            disc: [rgb(0xfff0d8), rgb(0xffb673)],
            glow: rgb(0xff9d5c),
            cloud: [rgb(0xf0a07c), rgb(0x59406f)],
            bark: rgb(0x1a1224),
            bloom: [
                rgb(0x7c4470),
                rgb(0xad6289),
                rgb(0xd98ba6),
                rgb(0xf3b3bb),
                rgb(0xffd6cd),
            ],
            shade: rgb(0x3a2560),
            much: [0.5, 0.8, 0.36, 0.2, 0.45, 0.8, 0.45, 0.0],
        },
        Phase::Night => Look {
            sky: [
                rgb(0x060b20),
                rgb(0x0b1533),
                rgb(0x142349),
                rgb(0x203560),
                rgb(0x34507e),
            ],
            haze: rgb(0x2c4570),
            deep: rgb(0x091126),
            water: rgb(0xb9cdf2),
            sun: rgb(0xdfe8ff),
            disc: [rgb(0xfdfaee), rgb(0xdfe4f2)],
            glow: rgb(0x9db8ee),
            cloud: [rgb(0x6d83b4), rgb(0x1d2c52)],
            bark: rgb(0x0a0d1f),
            bloom: [
                rgb(0x453459),
                rgb(0x6a4f7e),
                rgb(0x92709b),
                rgb(0xb793b2),
                rgb(0xd4b8cc),
            ],
            shade: rgb(0x0b1436),
            much: [0.3, 0.55, 0.62, 0.0, 1.0, 1.0, 0.22, 0.0],
        },
    }
}

const fn air(scene: Scene, phase: Phase) -> Option<Air> {
    let (sky, haze, deep, water, cloud) = match (scene, phase) {
        (Scene::Bamboo, Phase::Dawn) => (
            [
                rgb(0x6f8f8a),
                rgb(0x9db8a4),
                rgb(0xcfd6b0),
                rgb(0xefe0b4),
                rgb(0xfdf0cf),
            ],
            rgb(0xd9dcb8),
            rgb(0x22382f),
            rgb(0xfff2cf),
            [rgb(0xfff3dc), rgb(0xb5c4a6)],
        ),
        (Scene::Bamboo, Phase::Morning) => (
            [
                rgb(0x8fc0c0),
                rgb(0xb3d6c4),
                rgb(0xd3e8c8),
                rgb(0xe9f3d2),
                rgb(0xf7f8e0),
            ],
            rgb(0xd3e6c4),
            rgb(0x234a36),
            rgb(0xf7fff0),
            [rgb(0xffffff), rgb(0xc4dcc4)],
        ),
        (Scene::Bamboo, Phase::Afternoon) => (
            [
                rgb(0x86c3cf),
                rgb(0xaad8d0),
                rgb(0xcdebcf),
                rgb(0xe4f5d3),
                rgb(0xf4fbdf),
            ],
            rgb(0xc4e2b8),
            rgb(0x1f4a33),
            rgb(0xf7fff0),
            [rgb(0xffffff), rgb(0xb8d8c4)],
        ),
        (Scene::Bamboo, Phase::Golden) => (
            [
                rgb(0x8a8f6e),
                rgb(0xc0a868),
                rgb(0xecc06e),
                rgb(0xffd07f),
                rgb(0xffe6a6),
            ],
            rgb(0xeac67f),
            rgb(0x2e3a24),
            rgb(0xffedb8),
            [rgb(0xffe6b0), rgb(0xc0a070)],
        ),
        (Scene::Bamboo, Phase::Dusk) => (
            [
                rgb(0x16233a),
                rgb(0x243a4a),
                rgb(0x3f5a58),
                rgb(0x7d7a5e),
                rgb(0xc39a66),
            ],
            rgb(0x5a6a5e),
            rgb(0x0f1d20),
            rgb(0xffcf8a),
            [rgb(0xc8b088), rgb(0x35505a)],
        ),
        (Scene::Bamboo, Phase::Night) => (
            [
                rgb(0x050d18),
                rgb(0x0a1826),
                rgb(0x122638),
                rgb(0x1d3a4a),
                rgb(0x2f5560),
            ],
            rgb(0x234450),
            rgb(0x06121a),
            rgb(0xb5dcd8),
            [rgb(0x5a8088), rgb(0x17303c)],
        ),
        (Scene::Alpine, Phase::Dawn) => (
            [
                rgb(0x4f6aa8),
                rgb(0x8794cc),
                rgb(0xc9aacb),
                rgb(0xf5bdb8),
                rgb(0xffdcc4),
            ],
            rgb(0xd3b9cf),
            rgb(0x35466e),
            rgb(0xffe4dc),
            [rgb(0xffe2dc), rgb(0xa99ac8)],
        ),
        (Scene::Alpine, Phase::Morning) => (
            [
                rgb(0x4a93d8),
                rgb(0x7fbbe8),
                rgb(0xb2daf2),
                rgb(0xd8ecf6),
                rgb(0xeef6f7),
            ],
            rgb(0xc2dcec),
            rgb(0x35566e),
            rgb(0xf5fbff),
            [rgb(0xffffff), rgb(0xb4cce4)],
        ),
        (Scene::Alpine, Phase::Afternoon) => (
            [
                rgb(0x2f7fd0),
                rgb(0x62a8e2),
                rgb(0x9accee),
                rgb(0xc6e3f4),
                rgb(0xe6f2f6),
            ],
            rgb(0xb4d3e8),
            rgb(0x2c4f6c),
            rgb(0xf5fbff),
            [rgb(0xffffff), rgb(0xa4c2e0)],
        ),
        (Scene::Alpine, Phase::Golden) => (
            [
                rgb(0x5a6cb0),
                rgb(0x9a86bb),
                rgb(0xe39fa6),
                rgb(0xffad86),
                rgb(0xffd09a),
            ],
            rgb(0xe5a79c),
            rgb(0x4a3f68),
            rgb(0xffe0c8),
            [rgb(0xffd6b8), rgb(0xb184b0)],
        ),
        (Scene::Alpine, Phase::Dusk) => (
            [
                rgb(0x111a40),
                rgb(0x2b3164),
                rgb(0x5a4684),
                rgb(0xa8648c),
                rgb(0xeb9a8a),
            ],
            rgb(0x8d6a90),
            rgb(0x171d3f),
            rgb(0xffbfb0),
            [rgb(0xe898a0), rgb(0x4a3f78)],
        ),
        (Scene::Alpine, Phase::Night) => (
            [
                rgb(0x050a1f),
                rgb(0x0a1534),
                rgb(0x13254c),
                rgb(0x1f3b66),
                rgb(0x3a5f8c),
            ],
            rgb(0x2b4a74),
            rgb(0x081228),
            rgb(0xc4d8f8),
            [rgb(0x6d86ba), rgb(0x1a2c54)],
        ),
        (Scene::Coast, Phase::Dawn) => (
            [
                rgb(0x4c6c9e),
                rgb(0x8296bd),
                rgb(0xc7b3bf),
                rgb(0xf6c8a8),
                rgb(0xffe2b8),
            ],
            rgb(0xdcc0b8),
            rgb(0x2f4560),
            rgb(0xffe8cc),
            [rgb(0xffe4d2), rgb(0xa8a0c0)],
        ),
        (Scene::Coast, Phase::Morning) => (
            [
                rgb(0x4f9fd8),
                rgb(0x86c6e8),
                rgb(0xb9e0ee),
                rgb(0xdff0ea),
                rgb(0xf8f3dc),
            ],
            rgb(0xbfdde2),
            rgb(0x2a5a6c),
            rgb(0xf5fdff),
            [rgb(0xffffff), rgb(0xb0cee0)],
        ),
        (Scene::Coast, Phase::Afternoon) => (
            [
                rgb(0x2f8ace),
                rgb(0x5fb1e0),
                rgb(0x98d3ec),
                rgb(0xc8e9ee),
                rgb(0xe8f5ea),
            ],
            rgb(0xb0d8e2),
            rgb(0x1f5468),
            rgb(0xf5fdff),
            [rgb(0xffffff), rgb(0x9cc4dc)],
        ),
        (Scene::Coast, Phase::Golden) => (
            [
                rgb(0x5f7bb0),
                rgb(0xa892ae),
                rgb(0xefaa86),
                rgb(0xffa564),
                rgb(0xffce7c),
            ],
            rgb(0xeead88),
            rgb(0x4a3c5a),
            rgb(0xffe4bc),
            [rgb(0xffdcac), rgb(0xc08498)],
        ),
        (Scene::Coast, Phase::Dusk) => (
            [
                rgb(0x101c3e),
                rgb(0x22345e),
                rgb(0x50486f),
                rgb(0xa8605c),
                rgb(0xee9a5e),
            ],
            rgb(0xa07070),
            rgb(0x14203c),
            rgb(0xffb87e),
            [rgb(0xf0a07c), rgb(0x4c426e)],
        ),
        (Scene::Coast, Phase::Night) => (
            [
                rgb(0x040a1c),
                rgb(0x081630),
                rgb(0x102746),
                rgb(0x1c3c5e),
                rgb(0x2f5a7a),
            ],
            rgb(0x264a68),
            rgb(0x071324),
            rgb(0xb9d2f2),
            [rgb(0x6484b0), rgb(0x182c50)],
        ),
        // The colors in `look` were mixed for the cherry blossom. A picture of
        // one's own keeps them for the light on the glass.
        (Scene::Sakura | Scene::Custom, _) => return None,
    };
    Some(Air {
        sky,
        haze,
        deep,
        water,
        cloud,
    })
}

/// Clouds, fireflies, whatever drifts in front, and birds: how much of each.
fn life(scene: Scene, phase: Phase, much: [f32; 8]) -> [f32; 8] {
    let [glowing, clouds, shading, daylight, stars, fireflies, petals, birds] = much;
    match scene {
        Scene::Sakura | Scene::Custom => much,
        // Leaves fall slower than petals do, and less by night.
        Scene::Bamboo => [
            glowing,
            clouds * 0.7,
            shading,
            daylight,
            stars * 0.6,
            fireflies,
            petals * 0.8,
            0.0,
        ],
        // It snows at any hour. No firefly lives up there.
        Scene::Alpine => {
            let snow = if matches!(phase, Phase::Night) {
                0.8
            } else {
                1.0
            };
            [
                glowing,
                clouds,
                shading,
                daylight,
                stars,
                0.0,
                snow,
                birds * 0.6,
            ]
        }
        Scene::Coast => [glowing, clouds, shading, daylight, stars, 0.0, 0.0, birds],
    }
}

/// When each phase is fully there. Between two entries the light moves on, and
/// between two entries of the same phase it rests.
const HOURS: [(f32, Phase); 11] = [
    (-180.0, Phase::Night), // 21:00 the day before
    (270.0, Phase::Night),
    (360.0, Phase::Dawn),
    (510.0, Phase::Morning),
    (630.0, Phase::Morning),
    (780.0, Phase::Afternoon),
    (930.0, Phase::Afternoon),
    (1050.0, Phase::Golden),
    (1095.0, Phase::Golden),
    (1170.0, Phase::Dusk),
    (1260.0, Phase::Night),
];
const SUNRISE: f32 = 310.0;
const SUNSET: f32 = 1160.0;
const MOONRISE: f32 = 1190.0;
const MOONSET: f32 = 290.0;

/// The picture of the land for a phase. Morning and afternoon share one.
fn land(phase: Phase) -> &'static str {
    match phase {
        Phase::Dawn => "dawn",
        Phase::Morning | Phase::Afternoon => "day",
        Phase::Golden => "golden",
        Phase::Dusk => "dusk",
        Phase::Night => "night",
    }
}

/// The sun or the moon, as a share of the picture. Below 0.79 it is under the horizon.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Orb {
    pub x: f32,
    pub y: f32,
    pub moon: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Daylight {
    pub minute: f32,
    pub scene: Scene,
    pub phase: Phase,
    pub orb: Orb,
    pub sky: Vec<String>,
    pub haze: String,
    pub deep: String,
    pub water: String,
    pub sun: String,
    pub disc: Vec<String>,
    pub glow: String,
    pub cloud: Vec<String>,
    pub bark: String,
    pub bloom: Vec<String>,
    pub shade: String,
    /// The pictures to lay over each other, and how much of the last one.
    pub lands: [&'static str; 2],
    pub blend: f32,
    pub glowing: f32,
    pub clouds: f32,
    pub shading: f32,
    pub daylight: f32,
    pub stars: f32,
    pub fireflies: f32,
    pub petals: f32,
    pub birds: f32,
}

/// The two phases around a minute, and how far the light is between them.
fn between(minute: f32) -> (Phase, Phase, f32) {
    // After the last entry it is night until the first entry comes around.
    let at = if minute >= HOURS[HOURS.len() - 1].0 {
        minute - DAY
    } else {
        minute
    };
    let i = HOURS[1..].iter().take_while(|h| h.0 <= at).count();
    let (a, b) = (HOURS[i], HOURS[(i + 1).min(HOURS.len() - 1)]);
    let t = ((at - a.0) / (b.0 - a.0).max(1.0)).clamp(0.0, 1.0);
    (a.1, b.1, t * t * (3.0 - 2.0 * t))
}

fn orb(minute: f32) -> Orb {
    let arc = |t: f32| (t * std::f32::consts::PI).sin().max(0.0).powf(0.8);
    if (SUNRISE..=SUNSET).contains(&minute) {
        let t = (minute - SUNRISE) / (SUNSET - SUNRISE);
        return Orb {
            x: 0.46 + 0.27 * t,
            y: 0.8 - 0.66 * arc(t),
            moon: false,
        };
    }
    let since = (minute - MOONRISE).rem_euclid(DAY);
    let t = (since / (MOONSET + DAY - MOONRISE)).min(1.0);
    Orb {
        x: 0.4 + 0.36 * t,
        y: 0.8 - 0.58 * arc(t),
        moon: true,
    }
}

/// The light at a minute of the local day. Any number is accepted and wrapped.
pub fn at(minute: f32, scene: Scene) -> Daylight {
    let minute = if minute.is_finite() {
        // A tiny negative number would round up to a whole day.
        minute.rem_euclid(DAY) % DAY
    } else {
        0.0
    };
    let (from, to, t) = between(minute);
    let seen = |phase| {
        let mut look = look(phase);
        look.much = life(scene, phase, look.much);
        if let Some(air) = air(scene, phase) {
            (look.sky, look.haze, look.deep) = (air.sky, air.haze, air.deep);
            (look.water, look.cloud) = (air.water, air.cloud);
        }
        look
    };
    let (a, b) = (seen(from), seen(to));
    let one = |x: Rgb, y: Rgb| hex(blend(x, y, t));
    let all = |x: &[Rgb], y: &[Rgb]| x.iter().zip(y).map(|(x, y)| one(*x, *y)).collect();
    let [glowing, clouds, shading, daylight, stars, fireflies, petals, birds] =
        std::array::from_fn(|i| mix(a.much[i], b.much[i], t));
    Daylight {
        minute,
        scene,
        phase: if t < 0.5 { from } else { to },
        orb: orb(minute),
        sky: all(&a.sky, &b.sky),
        haze: one(a.haze, b.haze),
        deep: one(a.deep, b.deep),
        water: one(a.water, b.water),
        sun: one(a.sun, b.sun),
        disc: all(&a.disc, &b.disc),
        glow: one(a.glow, b.glow),
        cloud: all(&a.cloud, &b.cloud),
        bark: one(a.bark, b.bark),
        bloom: all(&a.bloom, &b.bloom),
        shade: one(a.shade, b.shade),
        lands: [land(from), land(to)],
        blend: if land(from) == land(to) { 0.0 } else { t },
        glowing,
        clouds,
        shading,
        daylight,
        stars,
        fireflies,
        petals,
        birds,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACES: [Scene; 4] = [Scene::Sakura, Scene::Bamboo, Scene::Alpine, Scene::Coast];

    fn at(minute: f32) -> Daylight {
        super::at(minute, Scene::Sakura)
    }
    fn clock(h: u32, m: u32) -> Daylight {
        at((h * 60 + m) as f32)
    }
    fn channels(d: &Daylight) -> Vec<i32> {
        d.sky
            .iter()
            .chain([&d.haze, &d.deep, &d.water, &d.shade])
            .chain(&d.bloom)
            .chain(&d.cloud)
            .flat_map(|c| [1, 3, 5].map(|i| i32::from_str_radix(&c[i..i + 2], 16).unwrap()))
            .collect()
    }

    #[test]
    fn each_part_of_the_day_has_its_phase() {
        for (h, m, phase) in [
            (0, 0, Phase::Night),
            (3, 30, Phase::Night),
            (6, 0, Phase::Dawn),
            (9, 0, Phase::Morning),
            (14, 0, Phase::Afternoon),
            (18, 0, Phase::Golden),
            (19, 30, Phase::Dusk),
            (21, 0, Phase::Night),
            (23, 59, Phase::Night),
        ] {
            assert_eq!(clock(h, m).phase, phase, "{h}:{m:02}");
        }
    }

    #[test]
    fn phases_follow_each_other_once_a_day() {
        let mut seen = vec![at(0.0).phase];
        for m in 0..DAY as u32 {
            let phase = at(m as f32).phase;
            if seen.last() != Some(&phase) {
                seen.push(phase);
            }
        }
        use Phase::*;
        assert_eq!(seen, [Night, Dawn, Morning, Afternoon, Golden, Dusk, Night]);
    }

    #[test]
    fn the_light_never_jumps() {
        for (scene, m) in PLACES.iter().flat_map(|s| (0..DAY as u32).map(|m| (*s, m))) {
            let (a, b) = (super::at(m as f32, scene), super::at(m as f32 + 1.0, scene));
            for (x, y) in channels(&a).into_iter().zip(channels(&b)) {
                assert!((x - y).abs() <= 5, "{scene:?} at {m}: {x} to {y}");
            }
            for (x, y) in [
                (a.daylight, b.daylight),
                (a.stars, b.stars),
                (a.fireflies, b.fireflies),
                (a.petals, b.petals),
                (a.birds, b.birds),
            ] {
                assert!((x - y).abs() < 0.03 && (0.0..=1.0).contains(&x), "{m}");
            }
        }
    }

    #[test]
    fn pictures_change_only_while_they_are_fully_covered() {
        // How much of every picture is visible may not jump either.
        let share = |d: &Daylight, name| {
            let [a, b] = d.lands;
            (if a == name { 1.0 - d.blend } else { 0.0 }) + if b == name { d.blend } else { 0.0 }
        };
        for m in 0..DAY as u32 {
            for name in ["dawn", "day", "golden", "dusk", "night"] {
                let step = share(&at(m as f32), name) - share(&at(m as f32 + 1.0), name);
                // Two layers of the same picture count as one.
                let same = at(m as f32).lands[0] == at(m as f32).lands[1];
                assert!(step.abs() < 0.03 || same, "{name} at {m}");
            }
        }
    }

    #[test]
    fn sun_and_moon_change_places_below_the_horizon() {
        assert!(!clock(12, 0).orb.moon && clock(12, 0).orb.y < 0.2);
        assert!(clock(0, 0).orb.moon && clock(0, 0).orb.y < 0.35);
        // The evening sun stands where the film's camera flies to.
        let evening = clock(18, 15).orb;
        assert!((evening.x - 0.715).abs() < 0.02 && (evening.y - 0.6).abs() < 0.03);
        for m in 0..DAY as u32 {
            let (a, b) = (at(m as f32).orb, at(m as f32 + 1.0).orb);
            if a.moon != b.moon {
                assert!(a.y > 0.785 && b.y > 0.785, "minute {m}: {a:?} {b:?}");
            } else {
                assert!((a.y - b.y).abs() < 0.02 && b.x >= a.x || a.y > 0.785);
            }
        }
    }

    #[test]
    fn petals_by_day_and_fireflies_by_night() {
        let (noon, golden, night) = (clock(12, 0), clock(18, 0), clock(23, 0));
        assert!(noon.petals == 1.0 && noon.fireflies == 0.0 && noon.stars == 0.0);
        assert!(golden.birds == 1.0 && golden.fireflies == 0.0);
        assert!(night.fireflies == 1.0 && night.stars == 1.0 && night.birds == 0.0);
        assert!(night.petals < 0.3 && night.daylight == 0.0);
    }

    #[test]
    fn every_place_has_its_own_day() {
        for hour in [6, 9, 14, 18, 19, 23] {
            let skies = PLACES.map(|s| super::at((hour * 60) as f32, s).sky);
            for (i, sky) in skies.iter().enumerate() {
                assert!(!skies[..i].contains(sky), "{hour}:00");
            }
        }
        let night = |scene| super::at(23.0 * 60.0, scene);
        assert_eq!(night(Scene::Bamboo).fireflies, 1.0);
        assert_eq!(night(Scene::Alpine).fireflies, 0.0);
        // Snow falls through the night, and nothing falls on the shore.
        assert!(night(Scene::Alpine).petals > 0.7);
        assert_eq!(super::at(720.0, Scene::Coast).petals, 0.0);
        // A picture of one's own is lit like the first background.
        assert_eq!(super::at(720.0, Scene::Custom).sky, at(720.0).sky);
    }

    #[test]
    fn any_minute_is_safe() {
        assert_eq!(at(-60.0), at(DAY - 60.0));
        assert_eq!(at(DAY), at(0.0));
        assert_eq!(at(-1e-9).phase, Phase::Night);
        assert_eq!(at(f32::NAN).minute, 0.0);
        assert_eq!(at(f32::INFINITY).minute, 0.0);
        let json = serde_json::to_value(clock(18, 0)).unwrap();
        assert_eq!(json["phase"], "golden");
        assert_eq!(json["sky"].as_array().unwrap().len(), 5);
    }
}
