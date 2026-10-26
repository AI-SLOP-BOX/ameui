//! Small, dependency-free SVG icon set shared by Rust and `.ame` frontends.

const PATHS: &[(&str, &str)] = &[
    ("cursor", "<path d='M5 3 19 14l-6 1-3 6z'/>"),
    (
        "move",
        "<path d='M12 2v20M2 12h20M12 2l-3 4m3-4 3 4M22 12l-4-3m4 3-4 3M12 22l-3-4m3 4 3-4M2 12l4-3m-4 3 4 3'/>",
    ),
    ("rotate", "<path d='M19 8a8 8 0 1 0 2 6M19 3v5h-5'/>"),
    (
        "scale",
        "<path d='M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5M8 16 16 8'/>",
    ),
    (
        "particle",
        "<circle cx='12' cy='12' r='2.3' fill='#ff8a36' stroke='none'/><circle cx='5' cy='7' r='1.1'/><circle cx='18' cy='5' r='1.3'/><circle cx='19' cy='17' r='1.1'/><circle cx='7' cy='19' r='1.3'/><path d='M12 5v4m7 0-3 2m2 6-4-2m-6 2-1 3m0-9L5 8'/>",
    ),
    (
        "force",
        "<path d='M3 12c3-7 6 7 9 0s6-7 9 0' stroke='#ff8a36'/><circle cx='12' cy='12' r='2' fill='#ff8a36' stroke='none'/>",
    ),
    (
        "collision",
        "<circle cx='12' cy='12' r='8'/><circle cx='12' cy='12' r='3' stroke='#ff8a36'/><path d='M12 2v3m10 7h-3M12 22v-3M2 12h3'/>",
    ),
    (
        "play",
        "<path d='m8 5 11 7-11 7z' fill='#ff8a36' stroke='none'/>",
    ),
    (
        "stop",
        "<rect x='6' y='6' width='12' height='12' rx='1.5' fill='#d9dcdf' stroke='none'/>",
    ),
    (
        "folder",
        "<path d='M3 6h6l2 2h10v11a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6z' fill='#ff8a36' fill-opacity='.15' stroke='#d7dadd' stroke-width='1.6' stroke-linejoin='round'/>",
    ),
    (
        "folder_open",
        "<path d='M3 6h7l2 2h9l-2 10H3z' fill='#ff8a36' fill-opacity='.18'/><path d='M3 10h18'/>",
    ),
    (
        "search",
        "<circle cx='10.5' cy='10.5' r='6.5'/><path d='m15.5 15.5 5 5'/>",
    ),
    (
        "eye",
        "<path d='M2.5 12s3.3-6 9.5-6 9.5 6 9.5 6-3.3 6-9.5 6-9.5-6-9.5-6z'/><circle cx='12' cy='12' r='2.5' stroke='#ff8a36'/>",
    ),
    (
        "eye_off",
        "<path d='m3 3 18 18M10.6 6.2A10.8 10.8 0 0 1 12 6c6.2 0 9.5 6 9.5 6a16 16 0 0 1-3 3.7M6.2 6.8C3.8 8.4 2.5 12 2.5 12s3.3 6 9.5 6c.9 0 1.8-.1 2.6-.4'/><path d='M10 10a2.8 2.8 0 0 0 4 4'/>",
    ),
    (
        "lock",
        "<rect x='4' y='10' width='16' height='12' rx='2'/><path d='M8 10V7a4 4 0 1 1 8 0v3'/><path d='M12 14v4'/>",
    ),
    (
        "unlock",
        "<rect x='4' y='10' width='16' height='12' rx='2'/><path d='M8 10V7a4 4 0 0 1 7.7-1.5'/><path d='M12 14v4'/>",
    ),
    (
        "camera",
        "<path d='M4 8h4l1.5-2h5L16 8h4v11H4z'/><circle cx='12' cy='13.5' r='3.5' stroke='#ff8a36'/>",
    ),
    (
        "light",
        "<path d='M9 18h6m-5 3h4m-2-19a7 7 0 0 0-4 12.7c.8.5 1 1.2 1 2.3h6c0-1.1.2-1.8 1-2.3A7 7 0 0 0 12 2z'/>",
    ),
    (
        "environment",
        "<circle cx='12' cy='12' r='9'/><path d='M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18'/>",
    ),
    (
        "emitter",
        "<circle cx='12' cy='12' r='3' fill='#ff8a36' stroke='none'/><circle cx='12' cy='12' r='7'/><path d='M12 1v3m0 16v3M1 12h3m16 0h3'/>",
    ),
    (
        "spark",
        "<path d='M12 2 14.4 9.6 22 12l-7.6 2.4L12 22l-2.4-7.6L2 12l7.6-2.4z' fill='#ff8a36' fill-opacity='.26'/>",
    ),
    (
        "grid",
        "<rect x='3' y='3' width='7' height='7' rx='1'/><rect x='14' y='3' width='7' height='7' rx='1'/><rect x='3' y='14' width='7' height='7' rx='1'/><rect x='14' y='14' width='7' height='7' rx='1'/>",
    ),
    (
        "tree_branch",
        "<path d='M5 2v20M5 7h7' stroke='#7d858c'/><path d='M12 3h9l-3 4h-6z' fill='#ff8a36' fill-opacity='.24'/>",
    ),
    (
        "tree_end",
        "<path d='M5 2v11q0 4 4 4h3' stroke='#7d858c'/><path d='M12 14h9l-3 4h-6z' fill='#ff8a36' fill-opacity='.24'/>",
    ),
    (
        "home",
        "<path d='m3 11 9-8 9 8v9a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z'/>",
    ),
    (
        "check",
        "<path d='m5 12 4.5 4.5L19 7' stroke='#72c58a' stroke-width='2.2'/>",
    ),
    ("add", "<path d='M12 5v14M5 12h14'/>"),
    ("chevron_right", "<path d='m9 5 7 7-7 7'/>"),
    ("close", "<path d='m6 6 12 12M18 6 6 18'/>"),
    (
        "more",
        "<circle cx='5' cy='12' r='1' fill='#d7dadd'/><circle cx='12' cy='12' r='1' fill='#d7dadd'/><circle cx='19' cy='12' r='1' fill='#d7dadd'/>",
    ),
    (
        "upload",
        "<path d='M12 16V4m-5 5 5-5 5 5M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4'/>",
    ),
    (
        "pause",
        "<path d='M8 5h3v14H8zM15 5h3v14h-3z' fill='#d7dadd' stroke='none'/>",
    ),
    ("next", "<path d='M5 5v14l10-7zM19 5v14'/>"),
    ("previous", "<path d='M19 5v14L9 12zM5 5v14'/>"),
    (
        "settings",
        "<circle cx='12' cy='12' r='3'/><path d='m19.4 15 .1.1 1.4 1.1-1.4 2.4-1.7-.7a8 8 0 0 1-1.5.9l-.3 1.8h-2.8l-.3-1.8a8 8 0 0 1-1.5-.9l-1.7.7-1.4-2.4 1.4-1.1a7 7 0 0 1 0-1.8l-1.4-1.1 1.4-2.4 1.7.7a8 8 0 0 1 1.5-.9l.3-1.8h2.8l.3 1.8a8 8 0 0 1 1.5.9l1.7-.7 1.4 2.4-1.4 1.1a7 7 0 0 1-.1 1.7z'/>",
    ),
    (
        "edit",
        "<path d='M12 20h9M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4z'/>",
    ),
    (
        "music",
        "<path d='M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zm12-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0z'/>",
    ),
    (
        "film",
        "<rect x='2' y='3' width='20' height='18' rx='2'/><path d='M7 3v18M17 3v18M2 8h5M2 13h5M2 18h5M17 8h5M17 13h5M17 18h5'/>",
    ),
    (
        "help",
        "<circle cx='12' cy='12' r='9'/><path d='M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3m.08 4h.01'/>",
    ),
    (
        "export",
        "<path d='M12 3v12m-5-5 5-5 5 5M4 17v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3'/>",
    ),
    ("arrow_right", "<path d='M5 12h14m-6-6 6 6-6 6'/>"),
    ("minimize", "<path d='M5 12h14'/>"),
    (
        "maximize",
        "<rect x='4' y='4' width='16' height='16' rx='2'/>",
    ),
    (
        "effect",
        "<path d='M12 2 14.4 9.6 22 12l-7.6 2.4L12 22l-2.4-7.6L2 12l7.6-2.4z' fill='#ff8a36' fill-opacity='.35'/>",
    ),
];

/// Returns SVG markup for a named Ame icon, using a consistent 24px stroke grid.
pub fn svg(name: &str, size: u32) -> Option<String> {
    let (_, paths) = PATHS.iter().find(|(candidate, _)| *candidate == name)?;
    Some(format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'><g fill='none' stroke='#d7dadd' stroke-width='1.65' stroke-linecap='round' stroke-linejoin='round'>{paths}</g></svg>"
    ))
}

/// Names available to `.ame` and Rust callers.
pub fn names() -> impl Iterator<Item = &'static str> {
    PATHS.iter().map(|(name, _)| *name)
}
