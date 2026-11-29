use super::*;
use crate::color::{Vision, delta_e};
use serde_json::Value;

/// The reference samples, in order. `reference.json` holds the values the design reference gave
/// for them; a change to the rule changes both.
const SAMPLES: [(&str, &[&str]); 6] = [
    (
        "Google",
        &[
            "#ac725e", "#d06b64", "#f83a22", "#fa573c", "#ff7537", "#ffad46", "#42d692", "#16a765",
            "#7bd148", "#b3dc6c", "#fbe983", "#fad165", "#92e1c0", "#9fe1e7", "#9fc6e7", "#4986e7",
            "#9a9cff", "#b99aff", "#c2c2c2", "#cabdbf", "#cca6ac", "#f691b2", "#cd74e6", "#a47ae2",
        ],
    ),
    (
        "Outlook",
        &[
            "#a6d1f5", "#87d28e", "#fcab73", "#c0c0c0", "#f4d07a", "#79d1c9", "#e5a7d2", "#d0b494",
            "#f09da4",
        ],
    ),
    (
        "iCloud",
        &[
            "#FF2968FF",
            "#FF9500FF",
            "#FFCC00FF",
            "#63DA38FF",
            "#1BADF8FF",
            "#CC73E1FF",
            "#A2845EFF",
        ],
    ),
    (
        "Fastmail",
        &[
            "#3a87ad", "#e9a73d", "#d0566a", "#5aa564", "#8e6bbf", "#36a3a9",
        ],
    ),
    (
        "Extremes",
        &[
            "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#ff00ff", "#ff0000", "#000000", "#111111",
            "#808080", "#ffffff", "#f0f",
        ],
    ),
    ("No color", &["", "auto", "none", "#12345"]),
];

/// The reference's own parity limit for its design-system copy.
const SAME: f64 = 0.5;

fn grounds(theme: &str) -> Grounds {
    let tokens = crate::bundled();
    let first = &tokens.color.themes[0].id;
    let get = |name: &str| {
        let token = tokens
            .color
            .tokens
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("token {name}"));
        Oklch::parse(token.value.get(theme, first).expect("value"))
            .expect("oklch")
            .srgb()
    };
    Grounds {
        canvas: get("canvas"),
        surface: get("surface"),
        surface_hover: get("surface-hover"),
        off_hours: get("cal-off-hours"),
    }
}

fn themes() -> Vec<String> {
    crate::bundled()
        .color
        .themes
        .iter()
        .map(|t| t.id.clone())
        .collect()
}

fn place(values: &[&str]) -> Vec<Option<Placed>> {
    let sources: Vec<_> = values
        .iter()
        .map(|v| read(v).map_or(Source::None, Source::Server))
        .collect();
    separate(&sources)
}

fn roles(t: &Tone) -> [(&'static str, Oklch); 7] {
    [
        ("fill", t.fill),
        ("hover", t.hover),
        ("bar", t.bar),
        ("ink", t.ink),
        ("on-bar", t.on_bar),
        ("past", t.past),
        ("past-ink", t.past_ink),
    ]
}

#[test]
fn matches_the_reference_on_every_sample_and_theme() {
    let reference: Value = serde_json::from_str(include_str!("reference.json")).unwrap();
    let (mut compared, mut exact) = (0, 0);
    for theme in themes() {
        let g = grounds(&theme);
        assert_eq!(g.dark(), theme.contains("dark"), "{theme}: theme family");
        for (label, values) in SAMPLES {
            let want = reference[&theme][label].as_array().expect("sample set");
            assert_eq!(want.len(), values.len(), "{theme} {label}: sample count");
            for ((value, placed), want) in values.iter().zip(place(values)).zip(want) {
                let Some(placed) = placed else {
                    assert!(want.is_null(), "{theme} {label} {value:?}: no color");
                    continue;
                };
                for (role, got) in roles(&tone(placed, &g)) {
                    let expected = Oklch::parse(want[role].as_str().expect("role")).unwrap();
                    let d = delta_e(got.srgb(), expected.srgb(), Vision::Normal);
                    assert!(
                        d <= SAME,
                        "{theme} {label} {value} {role}: {got} != {expected} (ΔE {d:.2})"
                    );
                    compared += 1;
                    exact += usize::from(got.to_string() == want[role]);
                }
            }
        }
    }
    assert!(compared > 1500, "{compared} colors compared");
    // The same steps in both copies: every color is the reference's, to the last digit.
    assert_eq!(
        exact, compared,
        "{exact} of {compared} colors match exactly"
    );
}

/// The contrast rules of the reference's `check()`, for the samples and the person's picks: text
/// 7:1, the bar and its check mark 3:1.
#[test]
fn every_color_meets_its_contrast() {
    let picks: Vec<_> = (0..PICKS.len())
        .map(|i| Source::Picked(pick(i).unwrap()))
        .collect();
    for theme in themes() {
        let g = grounds(&theme);
        let walls = g.all();
        let mut sets: Vec<Vec<Option<Placed>>> = SAMPLES.iter().map(|(_, v)| place(v)).collect();
        sets.push(separate(&picks));
        for placed in sets.into_iter().flatten().flatten() {
            let t = tone(placed, &g);
            let on = |fg: Oklch, grounds: &[[f64; 3]]| worst(fg, grounds);
            let tiles: Vec<_> = [t.fill.srgb(), t.hover.srgb()]
                .into_iter()
                .chain(walls)
                .collect();
            let past: Vec<_> = std::iter::once(t.past.srgb()).chain(walls).collect();
            assert!(on(t.ink, &tiles) >= 7.0, "{theme} {placed:?} ink");
            assert!(on(t.past_ink, &past) >= 7.0, "{theme} {placed:?} past ink");
            assert!(on(t.bar, &walls) >= 3.0, "{theme} {placed:?} bar");
            assert!(
                on(t.on_bar, &[t.bar.srgb()]) >= 3.0,
                "{theme} {placed:?} mark"
            );
        }
    }
}

#[test]
fn reads_only_hex_colors() {
    let hex = |v: &str| read(v).map(|c| c.srgb().map(|x| (x * 255.0).round() as u8));
    assert_eq!(hex("#4986e7"), Some([0x49, 0x86, 0xe7]));
    assert_eq!(hex(" #4986E7 "), Some([0x49, 0x86, 0xe7]));
    assert_eq!(hex("#f0f"), Some([0xff, 0x00, 0xff]));
    // iCloud sends an alpha byte; it is ignored.
    assert_eq!(hex("#FF2968FF"), hex("#ff2968"));
    for bad in [
        "",
        "auto",
        "none",
        "#12345",
        "#1234567",
        "4986e7",
        "#gg0000",
        "rgb(1, 2, 3)",
        "javascript:alert(1)",
        "#éé",
        "#4986e7;",
        "##4986e7",
    ] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
}

/// Server strings are untrusted: no input panics, and only `#` with 3, 6 or 8 hex digits reads.
#[test]
fn any_server_string_is_safe() {
    let alphabet: Vec<char> = "#0123456789abcdefABCDEFgxz ;()é\u{0}".chars().collect();
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    for _ in 0..20_000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let len = (seed % 11) as usize;
        let value: String = (0..len)
            .map(|i| alphabet[((seed >> (i * 5)) % alphabet.len() as u64) as usize])
            .collect();
        let digits = value.trim().strip_prefix('#').unwrap_or("#");
        let well_formed =
            [3, 6, 8].contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_hexdigit());
        assert_eq!(read(&value).is_some(), well_formed, "{value:?}");
    }
}

#[test]
fn earlier_calendars_and_picks_never_move() {
    let google = SAMPLES[0].1;
    let all = place(google);
    // A new calendar at the end of the order moves no calendar before it.
    for n in 1..google.len() {
        assert_eq!(place(&google[..n]), all[..n], "after {n} calendars");
    }
    // A pick between them keeps its color and changes no other calendar.
    let pink = pick(11).unwrap();
    let mut sources: Vec<_> = google
        .iter()
        .map(|v| Source::Server(read(v).unwrap()))
        .collect();
    sources.insert(3, Source::Picked(pink));
    let mut with_pick = separate(&sources);
    assert_eq!(
        with_pick.remove(3),
        Some(Placed {
            color: pink,
            step: 0
        })
    );
    assert_eq!(with_pick, all);
}

#[test]
fn a_close_color_turns_its_hue_and_a_second_gray_steps() {
    // Personal #4986e7 first; a near blue turns by the smallest step that frees it.
    let placed = place(&[
        "#4986e7", "#0082c9", "#808080", "#c0c0c0", "#ffffff", "#000000",
    ]);
    let [
        Some(personal),
        Some(projects),
        Some(gray),
        Some(second),
        Some(third),
        Some(fourth),
    ] = placed[..]
    else {
        panic!("{placed:?}")
    };
    assert_eq!(personal.color, read("#4986e7").unwrap());
    let turn = projects.color.h - read("#0082c9").unwrap().h;
    assert!(turn.abs() > 0.5 && turn.abs() <= 30.0, "turned by {turn}");
    assert_eq!(
        (gray.step, second.step, third.step, fourth.step),
        (0, 1, 2, 2)
    );
}

/// A stored pick is untrusted: a value out of range or not finite keeps the account shades, and no
/// value makes the rule loop without end (a chroma of 1e9 took days before the ceiling).
#[test]
fn a_bad_pick_ends_at_once_and_keeps_the_account_shades() {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let g = grounds("dark");
        let bad = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, 1e9, -5.0];
        let colors = bad.iter().flat_map(|&x| {
            [
                Oklch::new(x, 0.15, 10.0),
                Oklch::new(0.5, x, 10.0),
                Oklch::new(0.5, 0.15, x),
            ]
        });
        for color in colors {
            let usable = (0.0..=1.0).contains(&color.l)
                && (0.0..=0.4).contains(&color.c)
                && color.h.is_finite();
            let placed = separate(&[Source::Picked(color)]);
            assert_eq!(placed[0].is_some(), usable, "{color:?}");
        }
        // Called directly with any chroma, the gamut trim still ends.
        for c in bad {
            tone(
                Placed {
                    color: Oklch::new(0.5, c, 10.0),
                    step: 0,
                },
                &g,
            );
        }
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("the rule ends for every bad pick");
}
