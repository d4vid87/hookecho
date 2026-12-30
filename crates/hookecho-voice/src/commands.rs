//! Closed grammar. Only station and place slots may contain free text.
//! A place search fills a local draft. It never submits a geocoding request.
const PRODUCTS: &[(&str, &[&str])] = &[
    ("REF", &["reflectivity", "base reflectivity", "ref"]),
    (
        "VEL",
        &["velocity", "base velocity", "radial velocity", "vel"],
    ),
    (
        "SRV",
        &["storm relative velocity", "storm relative", "srv", "s r v"],
    ),
    (
        "CC",
        &[
            "correlation coefficient",
            "correlation",
            "cc",
            "c c",
            "see see",
            "rho hv",
            "rho",
        ],
    ),
    (
        "ZDR",
        &[
            "differential reflectivity",
            "zdr",
            "z d r",
            "zee dee are",
            "zed dee are",
            "zee dee ar",
        ],
    ),
    (
        "KDP",
        &["specific differential phase", "kdp", "k d p", "kay dee pee"],
    ),
    (
        "PHI",
        &[
            "differential phase",
            "phidp",
            "p h i",
            "phi",
            "phi dp",
            "phi d p",
            "fie d p",
            // TinyASR can transcribe a standalone spoken "Phi D P" this way.
            "five dp",
            "phi dee pee",
            "fie dee pee",
        ],
    ),
    ("SW", &["spectrum width", "spectral width", "sw", "s w"]),
];

// One insertion, substitution or deletion within ONE long descriptive word.
// No edits across word boundaries, in an abbreviation, number, verb or ID.
fn close(a: &str, b: &str) -> bool {
    let mut errors = 0;
    if a.split_whitespace().count() != b.split_whitespace().count() {
        return false;
    }
    for (x, y) in a.split_whitespace().zip(b.split_whitespace()) {
        if x == y {
            continue;
        }
        errors += 1;
        if errors > 1 || y.len() < 6 || !x.bytes().all(|x| x.is_ascii_alphabetic()) {
            return false;
        }
        let (s, l) = if x.len() < y.len() { (x, y) } else { (y, x) };
        if l.len() - s.len() > 1 {
            return false;
        }
        let i = s.bytes().zip(l.bytes()).take_while(|(a, b)| a == b).count();
        if s[i + usize::from(s.len() == l.len())..] != l[i + 1..] {
            return false;
        }
    }
    true
}

fn station(name: &str) -> String {
    const RADIO: [&str; 26] = [
        "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india",
        "juliet", "kilo", "lima", "mike", "november", "oscar", "papa", "quebec", "romeo", "sierra",
        "tango", "uniform", "victor", "whiskey", "xray", "yankee", "zulu",
    ];
    let name = name
        .replace("double you", "w")
        .replace("x ray", "xray")
        .replace('.', " ");
    let code: Option<String> = name
        .split_whitespace()
        .map(|letter| match letter {
            "kay" => Some('k'),
            "eff" | "ef" => Some('f'),
            "ess" | "es" => Some('s'),
            s if s.len() == 1 => s.chars().next(),
            s => RADIO
                .iter()
                .position(|x| *x == s)
                .map(|i| (b'a' + i as u8) as char),
        })
        .collect();
    code.filter(|s| s.len() == 4).unwrap_or(name)
}

fn tilt(value: &str) -> Option<String> {
    let value = value
        .strip_suffix(" degrees")
        .or_else(|| value.strip_suffix(" degree"))
        .unwrap_or(value);
    let mut digits = String::new();
    for word in value.split_whitespace() {
        match word {
            "point" => digits.push('.'),
            s if s.bytes().all(|c| c.is_ascii_digit() || c == b'.') => digits.push_str(s),
            s => digits.push(char::from(
                b'0' + [
                    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
                ]
                .iter()
                .position(|w| *w == s)? as u8,
            )),
        }
    }
    let (whole, decimal) = digits.split_once('.').unwrap_or((&digits, "0"));
    if decimal.len() != 1 || whole.len() > 2 {
        return None;
    }
    let n = if whole.is_empty() {
        0
    } else {
        whole.parse::<u16>().ok()?
    };
    Some(format!("tilt:{}", n * 10 + decimal.parse::<u16>().ok()?))
}

fn view_name(s: &str) -> &str {
    let target = [
        "go to ",
        "switch to ",
        "change to ",
        "show me ",
        "show ",
        "open ",
        "select ",
        "enter ",
        "go back to ",
        "back to ",
        "turn on ",
    ]
    .iter()
    .find_map(|p| s.strip_prefix(p))
    .unwrap_or(s);
    let target = target.strip_prefix("the ").unwrap_or(target);
    [" view", " mode", " screen"]
        .iter()
        .find_map(|p| target.strip_suffix(p))
        .unwrap_or(target)
}

fn navigation(s: &str) -> Option<String> {
    let key = match view_name(s) {
        "radar" | "local radar" | "single" | "single pane" | "single radar" => "radar",
        "national" | "national radar" | "national overview" => "national",
        "dual" | "duel" | "two pane" | "two panes" | "2 pane" | "2 panes" | "dual pane"
        | "dual panes" | "split" => "dual",
        "quad" | "four pane" | "four panes" | "4 pane" | "4 panes" | "quad pane" | "quad panes" => {
            "quad"
        }
        "wipe" => "wipe",
        // TinyASR sometimes adds an introductory "I'm" or "can you".
        // Still require a complete phrase with an explicit direction.
        "zoom in all the way" | "zoom all the way in" | "maximum zoom"
        | "i'm zoom in all the way" | "can you zoom in all the way" => "zoomMax",
        "zoom out all the way" | "zoom all the way out" | "minimum zoom"
        | "i'm zoom out all the way" | "can you zoom out all the way" => "zoomMin",
        "zoom in" | "zoom the radar in" | "zoom the map in" | "zoom in on the map" => "zoomIn",
        "zoom out" | "zoom the radar out" | "zoom the map out" | "zoom out on the map" => "zoomOut",
        "3d" | "3 d" | "three d" | "three dee" => "3d",
        "2d" | "2 d" | "two d" | "two dee" | "flat" => "2d",
        "places" | "my places" | "saved places" => return Some("places".into()),
        "storm volume" => return Some("volume".into()),
        _ => return None,
    };
    Some(format!("view:{key}"))
}

fn add_place(s: &str) -> Option<String> {
    // Keep a spoken address separate from a label for the map center or pin.
    let rest = s.strip_prefix("add ").or_else(|| s.strip_prefix("save "))?;
    let rest = rest
        .strip_prefix("a ")
        .or_else(|| rest.strip_prefix("this "))
        .unwrap_or(rest);
    let rest = rest.strip_prefix("new ").unwrap_or(rest);
    let (kind, name) = rest.split_once(' ').unwrap_or((rest, ""));
    if matches!(kind, "place" | "location" | "pin" | "here") {
        let slot = if kind == "pin" { "pin" } else { "center" };
        if name.is_empty() || name == "here" {
            return Some(format!("{slot}:"));
        }
        if let Some(label) = ["as ", "called ", "named "]
            .iter()
            .find_map(|p| name.strip_prefix(p))
        {
            return Some(format!("{slot}:{label}"));
        }
        if matches!(name, "named" | "as" | "called") || kind == "pin" {
            return None;
        }
        return Some(format!("find:{}", name.strip_prefix("in ").unwrap_or(name)));
    }
    if rest == "places" {
        return Some("places".into());
    }
    s.strip_prefix("add ").map(|_| format!("find:{rest}"))
}

pub fn command(text: &str) -> Option<String> {
    parse(text, false)
}

/// The volume workstation has its own scan, product and view. Never resolve
/// a place, station or map action behind it.
pub fn volume_command(text: &str) -> Option<String> {
    parse(text, true)
}

fn volume_action(s: &str) -> Option<String> {
    let name = view_name(s);
    let key = match name {
        "top" | "top down" | "overhead" => "top",
        "slice" | "cross section" => "slice",
        "draw slice" | "draw a slice" | "draw cross section" => "draw",
        "rotation" | "rot" => "product:ROT",
        "map" | "radar" | "radar map" | "return to map" | "close volume" => "map",
        "split" | "split screen" => "split",
        "expand" | "expand volume" | "full volume" => "expand",
        "first scan" | "earliest scan" => "first",
        "last scan" | "latest scan" => "last",
        "peak" | "focus peak" | "strongest return" => "peak",
        "zoom in" => "in",
        "zoom out" => "out",
        "fit" | "fit scan" | "fit full scan" | "reset camera" => "fit",
        "profile" | "vertical profile" => "profile",
        "trends" | "trend" => "trends",
        "isosurface" | "iso surface" | "surface" => "iso",
        "outer shell" | "shell" => "shell",
        "hide profile" | "close profile" => "hide-profile",
        "hide trends" | "close trends" => "hide-trends",
        "hide isosurface" | "hide iso surface" | "hide surface" => "hide-iso",
        "hide outer shell" | "hide shell" => "hide-shell",
        "height one" | "height one time" | "height one times" | "height 1" | "height 1x" => {
            "height1"
        }
        "height two" | "height two times" | "height 2" | "height 2x" => "height2",
        "height three" | "height three times" | "height 3" | "height 3x" => "height3",
        _ => {
            return match navigation(s).as_deref() {
                Some("view:3d" | "volume") => Some("3d".into()),
                Some("view:2d") => Some("top".into()),
                _ => product(name).filter(|key| key != "product:PHI"),
            };
        }
    };
    Some(key.into())
}

fn parse(text: &str, volume: bool) -> Option<String> {
    if text.len() > 128 || !text.is_ascii() {
        return None;
    }
    let clean = text
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_ascii_lowercase()
        .replace(['-', ',', '/'], " ");
    let s = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.strip_prefix("please ").unwrap_or(&s);
    if s.split_whitespace().any(|word| word == "cancel") || s.contains("stop listening") {
        return Some("cancel".into());
    }
    if s.is_empty()
        || s.split_whitespace().any(|w| {
            matches!(
                w,
                "no" | "not" | "never" | "don't" | "dont" | "and" | "then" | "or"
            )
        })
    {
        return None;
    }
    // TinyASR sometimes inserts an article before this exact product request.
    if s == "the show spectrum width" {
        return Some("product:SW".into());
    }
    let plain = match s {
        "play" | "play radar" | "resume radar" | "resume playback" | "start playback" => "play",
        "pause" | "pause radar" | "pause playback" | "stop playback" => "pause",
        "next scan" | "the next scan" | "go to the next scan" => "next",
        "previous scan" | "the previous scan" | "go to the previous scan" => "previous",
        "higher tilt" | "hire tilt" | "tilt up" | "next tilt" => "tilt:up",
        "lower tilt" | "tilt down" | "previous tilt" => "tilt:down",
        _ => "",
    };
    if volume && !matches!(plain, "next" | "previous" | "play" | "pause") {
        return volume_action(s);
    }
    if !plain.is_empty() {
        return Some(plain.into());
    }
    if let Some(v) = s
        .strip_prefix("tilt ")
        .or_else(|| s.strip_prefix("set tilt to "))
    {
        // A minus sign or a separator must not turn -0.5 into 0.5 or 0,5 into 5.
        if text.contains(['-', ',', '/']) {
            return None;
        }
        return tilt(v);
    }
    if let Some(key) = navigation(s).or_else(|| add_place(s)) {
        return Some(key);
    }
    for pre in ["open station ", "switch to station ", "station ", "open "] {
        let Some(name) = s.strip_prefix(pre) else {
            continue;
        };
        let code = station(name);
        if pre != "open " || code.len() == 4 {
            return Some(format!("station:{code}"));
        }
    }
    if let Some(name) = s.strip_prefix("go to ") {
        return Some(format!(
            "place:{}",
            name.strip_prefix("saved place ").unwrap_or(name)
        ));
    }
    let target = ["show me ", "show ", "open ", "switch to ", "select "]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s);
    let target = target.strip_prefix("the ").unwrap_or(target);
    match target {
        "warnings" | "warnings panel" => return Some("warnings".into()),
        "layers" | "layers panel" => return Some("layers".into()),
        _ => {}
    }
    product(target)
}

fn product(target: &str) -> Option<String> {
    let mut matches = PRODUCTS
        .iter()
        .filter(|(_, names)| names.iter().any(|n| close(target, n)));
    let product = matches.next()?.0;
    matches
        .next()
        .is_none()
        .then(|| format!("product:{product}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_commands_stay_in_the_workstation() {
        for (phrase, key) in [
            ("Go to top view.", "top"),
            ("Show slice", "slice"),
            ("Draw a slice", "draw"),
            ("3D", "3d"),
            ("two dee", "top"),
            ("Switch to rotation", "product:ROT"),
            ("Show Storm-Relative Velocity.", "product:SRV"),
            ("The show spectrum width.", "product:SW"),
            ("K D P", "product:KDP"),
            ("Z D R", "product:ZDR"),
            ("next scan", "next"),
            ("the previous scan", "previous"),
            ("Zoom in...", "in"),
            ("Fit.", "fit"),
            ("Peak", "peak"),
            ("show profile", "profile"),
            ("Open trends", "trends"),
            ("hide outer shell", "hide-shell"),
            ("Show surface.", "iso"),
            ("Isosurface", "iso"),
            ("Split", "split"),
            ("Height two times", "height2"),
            ("Back to map", "map"),
            ("cancel", "cancel"),
        ] {
            assert_eq!(volume_command(phrase).as_deref(), Some(key), "{phrase}");
        }
        for phrase in [
            "add a place",
            "go to Dallas",
            "open station KFWS",
            "show warnings",
            "PhiDP",
            "tilt up",
            "don't zoom in",
            "top and slice",
            "split or map",
            "play then pause",
        ] {
            assert_eq!(volume_command(phrase), None, "{phrase}");
        }
        assert_eq!(command("split").as_deref(), Some("view:dual"));
        assert_eq!(command("go to top").as_deref(), Some("place:top"));
        assert_eq!(command("rotation"), None);
    }

    #[test]
    fn phrases() {
        for (phrase, intent) in [
            ("Reflectivity.", "product:REF"),
            ("Velocity.", "product:VEL"),
            ("Five DP.", "product:PHI"),
            ("Show Storm-Relative Velocity.", "product:SRV"),
            ("switch to radial velocity", "product:VEL"),
            ("select reflectivty", "product:REF"),
            ("Show PhiDP.", "product:PHI"),
            ("show zee dee are", "product:ZDR"),
            ("K D P", "product:KDP"),
            ("show spectrum width", "product:SW"),
            ("The show spectrum width.", "product:SW"),
            ("Show CC", "product:CC"),
            ("Open station Kilo Foxtrot Whiskey Sierra", "station:kfws"),
            ("station kay eff double you ess", "station:kfws"),
            ("Open K F W S", "station:kfws"),
            ("Open K.F.W.S.", "station:kfws"),
            ("Open station Kilo Tango Lima X-ray", "station:ktlx"),
            ("The previous scan.", "previous"),
            ("The next scan.", "next"),
            ("Hire tilt.", "tilt:up"),
            ("Zoom in all the way.", "view:zoomMax"),
            ("Please zoom out all the way!", "view:zoomMin"),
            ("Zoom all the way in", "view:zoomMax"),
            ("Zoom all the way out", "view:zoomMin"),
            ("I'm zoom in all the way...", "view:zoomMax"),
            ("Can you zoom out all the way?", "view:zoomMin"),
            ("Maximum zoom", "view:zoomMax"),
            ("Minimum zoom", "view:zoomMin"),
            ("Zoom in.", "view:zoomIn"),
            ("Please zoom out!", "view:zoomOut"),
            ("Zoom the radar in", "view:zoomIn"),
            ("Zoom out on the map", "view:zoomOut"),
            (
                "open station Dallas Fort Worth",
                "station:dallas fort worth",
            ),
            ("go to Dallas", "place:dallas"),
            ("go to saved place National", "place:national"),
            ("Go to National View.", "view:national"),
            ("Open quad", "view:quad"),
            ("switch to duel", "view:dual"),
            ("Show dual pane view", "view:dual"),
            ("two panes", "view:dual"),
            ("Show four panes", "view:quad"),
            ("go back to radar", "view:radar"),
            ("Radar", "view:radar"),
            ("single pane", "view:radar"),
            ("Go to 3D mode.", "view:3d"),
            ("Three D.", "view:3d"),
            ("Switch to the 2-D view", "view:2d"),
            ("Show me two dee", "view:2d"),
            ("Open places", "places"),
            ("Add a place", "center:"),
            ("Add place called Home.", "center:home"),
            ("Save this place as school", "center:school"),
            ("Save pin as Field Site", "pin:field site"),
            ("Add Dallas, Texas.", "find:dallas texas"),
            ("Add place Denver", "find:denver"),
            ("Go to storm volume", "volume"),
            ("tilt zero point five", "tilt:5"),
            ("tilt 1.5.", "tilt:15"),
            ("tilt down", "tilt:down"),
            ("Show me the layers", "layers"),
            ("open the warnings panel", "warnings"),
            ("Open storm volume", "volume"),
            ("play radar", "play"),
            ("pause radar", "pause"),
            ("next scan", "next"),
            ("resume radar", "play"),
            ("show velocity cancel", "cancel"),
            ("previous scan", "previous"),
            ("stop listening", "cancel"),
        ] {
            assert_eq!(command(phrase).as_deref(), Some(intent), "{phrase}");
        }
    }
    #[test]
    fn no_guessing() {
        for s in [
            "",
            "do not play",
            "don't play",
            "play no pause",
            "show velocity then reflectivity",
            "velocity or reflectivity",
            "not velocity",
            "the show not velocity",
            "the show station KFWS",
            "five degrees",
            "kay dee bee",
            "K D B",
            "ZDT",
            "tilt 0.55",
            "tilt -0.5",
            "tilt 0,5",
            "set tilt to 1/2",
            "hire",
            "play that next scan",
            "start listening",
            "open station KFWS and play",
            "erase radar",
            "don't switch to dual",
            "don't zoom in",
            "zoom in or out",
            "zoom",
            "zoom out ten times",
            "don't zoom in all the way",
            "zoom all the way",
            "moving all the way",
            "zooming all the way",
            "zoom in all the way or zoom out all the way",
            "3D and quad",
            "save pin as",
            "3d radar velocity",
        ] {
            assert_eq!(command(s), None, "{s}")
        }
        assert_ne!(
            command("open station KEFFWS").as_deref(),
            Some("station:kfws")
        );
    }
}
