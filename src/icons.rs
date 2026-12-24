//! Small, dependency-free SVG icon set shared by Rust and `.ame` frontends.
//!
//! Every glyph is stroke-based on a 24x24 grid and rendered through `svg()`,
//! `svg_with_color()` or `svg_tinted()`. Names are stored in sorted order so
//! `names()` yields a stable, unique, lexicographically ordered list.

/// Minimum/maximum accepted pixel size for a generated icon, matching the
/// clamp used by the filer thumbnail placeholders.
const MIN_ICON_SIZE: u32 = 1;
const MAX_ICON_SIZE: u32 = 1024;

const PATHS: &[(&str, &str)] = &[
    ("add", "<path d='M12 5v14M5 12h14'/>"),
    ("align_center", "<path d='M4 6h16M7 12h10M5 18h14'/>"),
    ("align_left", "<path d='M3 6h18M3 12h12M3 18h16'/>"),
    ("align_right", "<path d='M3 6h18M9 12h12M5 18h16'/>"),
    ("archive", "<path d='M3 4h18v4H3zM5 8v12h14V8M10 12h4'/>"),
    ("arrow_down", "<path d='M12 5v14m6-6-6 6-6-6'/>"),
    ("arrow_left", "<path d='M19 12H5m6-6-6 6 6 6'/>"),
    ("arrow_right", "<path d='M5 12h14m-6-6 6 6-6 6'/>"),
    ("arrow_up", "<path d='M12 19V5m-6 6 6-6 6 6'/>"),
    (
        "artifact",
        "<path d='M12 3 4 7.5v9L12 21l8-4.5v-9L12 3z'/><path d='M12 12 4 7.5M12 12l8-4.5M12 12v9'/>",
    ),
    (
        "audio",
        "<path d='M4 10v4h4l5 4V6l-5 4zM16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11'/>",
    ),
    ("back", "<path d='M19 12H5m6-6-6 6 6 6'/>"),
    (
        "bell",
        "<path d='M18 9a6 6 0 1 0-12 0c0 6-2 6-2 8h16c0-2-2-2-2-8M10 20a2 2 0 0 0 4 0'/>",
    ),
    (
        "bell_off",
        "<path d='m3 3 18 18M18 9a6 6 0 0 0-9.5-4.9M6 9c0 6-2 6-2 8h16M10 20a2 2 0 0 0 4 0'/>",
    ),
    ("bluetooth", "<path d='m7 7 10 10-5 4V3l5 4L7 17'/>"),
    ("bookmark", "<path d='M6 3h12v18l-6-4-6 4z'/>"),
    (
        "bookmark_add",
        "<path d='M6 3h10v18l-5-3.5L6 21z'/><path d='M18 5h4M20 3v4'/>",
    ),
    (
        "brush",
        "<path d='M9.06 11.9l8.07-8.06a2.85 2.85 0 1 1 4.03 4.03l-8.06 8.08'/><path d='M7.07 14.94c-1.66 0-3 1.35-3 3.02 0 1.33-2.5 1.52-2 2.02 1.08 1.1 2.49 2.02 4 2.02 2.2 0 4-1.8 4-4.04a3.01 3.01 0 0 0-3-3.02z'/>",
    ),
    (
        "bug",
        "<path d='M12 8a4 4 0 0 0-4 4v4a4 4 0 0 0 8 0v-4a4 4 0 0 0-4-4zM12 8V4M8 10 5 7m11 3 3-3M5 12H2m17 0h3M5 17l-3 2m17-2 3 2'/>",
    ),
    ("calendar", "<path d='M4 6h16v15H4zM4 10h16M8 3v4m8-4v4'/>"),
    (
        "camera",
        "<path d='M4 8h4l1.5-2h5L16 8h4v11H4z'/><circle cx='12' cy='13.5' r='3.5' stroke='#5e6ad2'/>",
    ),
    (
        "check",
        "<path d='m5 12 4.5 4.5L19 7' stroke='#72c58a' stroke-width='2.2'/>",
    ),
    (
        "check_circle",
        "<path d='M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 12l3 3 5-6'/>",
    ),
    ("chevron_down", "<path d='m5 9 7 7 7-7'/>"),
    ("chevron_left", "<path d='m15 5-7 7 7 7'/>"),
    ("chevron_right", "<path d='m9 5 7 7-7 7'/>"),
    ("chevron_up", "<path d='m5 15 7-7 7 7'/>"),
    ("circle", "<circle cx='12' cy='12' r='8'/>"),
    (
        "clock",
        "<circle cx='12' cy='12' r='9'/><path d='M12 7v5l3.5 2'/>",
    ),
    ("close", "<path d='m6 6 12 12M18 6 6 18'/>"),
    (
        "cloud",
        "<path d='M7 18a4 4 0 0 1-.5-8A6 6 0 0 1 18 11a3.5 3.5 0 0 1-.5 7z'/>",
    ),
    ("code", "<path d='m8 8-4 4 4 4m8-8 4 4-4 4M14 5l-4 14'/>"),
    (
        "collision",
        "<circle cx='12' cy='12' r='8'/><circle cx='12' cy='12' r='3' stroke='#5e6ad2'/><path d='M12 2v3m10 7h-3M12 22v-3M2 12h3'/>",
    ),
    (
        "comment_plus",
        "<path d='M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z'/><path d='M12 7v6M9 10h6'/>",
    ),
    (
        "copy",
        "<rect x='9' y='9' width='11' height='11' rx='2'/><path d='M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1'/>",
    ),
    (
        "create_new_folder",
        "<path d='M3 6h6l2 2h10v5M3 6v12a1 1 0 0 0 1 1h9M18 16v6M15 19h6'/>",
    ),
    ("cursor", "<path d='M6 4 20 14.5l-6 1-3 5.5z'/>"),
    (
        "cut",
        "<path d='M6 4a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM6 14a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM8 9 20 20M20 4 8 15'/>",
    ),
    (
        "database",
        "<path d='M12 3c5 0 9 1.3 9 3s-4 3-9 3-9-1.3-9-3 4-3 9-3zM3 6v12c0 1.7 4 3 9 3s9-1.3 9-3V6M3 12c0 1.7 4 3 9 3s9-1.3 9-3'/>",
    ),
    (
        "diamond",
        "<path d='M12 3l7 9-7 9-7-9z' fill='#5e6ad2' fill-opacity='.35'/>",
    ),
    ("diamond_outline", "<path d='M12 3l7 9-7 9-7-9z'/>"),
    ("download", "<path d='M12 4v11m-5-4 5 5 5-5M4 19h16'/>"),
    (
        "download_cloud",
        "<path d='M7 17a4 4 0 0 1-.5-8A6 6 0 0 1 18 10a3.5 3.5 0 0 1 0 7M12 12v7m-3-3 3 3 3-3'/>",
    ),
    (
        "edit",
        "<path d='M12 20h9M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4z'/>",
    ),
    (
        "effect",
        "<path d='M12 2 14.4 9.6 22 12l-7.6 2.4L12 22l-2.4-7.6L2 12l7.6-2.4z' fill='#5e6ad2' fill-opacity='.35'/>",
    ),
    (
        "emitter",
        "<circle cx='12' cy='12' r='3' fill='#5e6ad2' stroke='none'/><circle cx='12' cy='12' r='7'/><path d='M12 1v3m0 16v3M1 12h3m16 0h3'/>",
    ),
    (
        "environment",
        "<circle cx='12' cy='12' r='9'/><path d='M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18'/>",
    ),
    (
        "eraser",
        "<path d='m4 16 8-8a2 2 0 0 1 3 0l4 4a2 2 0 0 1 0 3l-5 5H8zM9 21h12M8 11l6 6'/>",
    ),
    (
        "error",
        "<circle cx='12' cy='12' r='9'/><path d='M12 7v6m0 4h.01'/>",
    ),
    (
        "export",
        "<path d='M12 3v12m-5-5 5-5 5 5M4 17v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3'/>",
    ),
    (
        "external_link",
        "<path d='M14 4h6v6M20 4l-9 9M18 13v6a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h6'/>",
    ),
    (
        "eye",
        "<path d='M2.5 12s3.3-6 9.5-6 9.5 6 9.5 6-3.3 6-9.5 6-9.5-6-9.5-6z'/><circle cx='12' cy='12' r='2.5' stroke='#5e6ad2'/>",
    ),
    (
        "eye_off",
        "<path d='m3 3 18 18M10.6 6.2A10.8 10.8 0 0 1 12 6c6.2 0 9.5 6 9.5 6a16 16 0 0 1-3 3.7M6.2 6.8C3.8 8.4 2.5 12 2.5 12s3.3 6 9.5 6c.9 0 1.8-.1 2.6-.4'/><path d='M10 10a2.8 2.8 0 0 0 4 4'/>",
    ),
    (
        "fast_forward",
        "<path d='m3 5 4 7-4 7zM13 5l4 7-4 7z' fill='#d7dadd' stroke='none'/>",
    ),
    (
        "file",
        "<path d='M6 2h8l5 5v14a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM14 2v5h5'/>",
    ),
    (
        "file_archive",
        "<path d='M6 2h8l5 5v14a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM14 2v5h5M10 12h4v4h-4z'/>",
    ),
    (
        "file_code",
        "<path d='M6 2h8l5 5v14a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM14 2v5h5M11 12l-2 2 2 2M15 12l2 2-2 2'/>",
    ),
    (
        "file_image",
        "<path d='M6 2h8l5 5v14a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM14 2v5h5M7 17l3-3 2 2 3-3 2 2'/>",
    ),
    (
        "file_text",
        "<path d='M6 2h8l5 5v14a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM14 2v5h5M8 13h8M8 17h6'/>",
    ),
    (
        "film",
        "<rect x='2' y='3' width='20' height='18' rx='2'/><path d='M7 3v18M17 3v18M2 8h5M2 13h5M2 18h5M17 8h5M17 13h5M17 18h5'/>",
    ),
    ("filter", "<path d='M3 5h18l-7 8v6l-4 2v-8z'/>"),
    ("flag", "<path d='M5 22V4m0 1h11l-2.5 3.5L16 12H5'/>"),
    (
        "flag_fill",
        "<path d='M6 21V4a1 1 0 0 1 1-1h9l-2.5 3.5L16 10H7a1 1 0 0 0-1 1v10' fill='#d7dadd' fill-opacity='.4' stroke='none'/><path d='M6 3v19'/>",
    ),
    (
        "folder",
        "<path d='M3 6h6l2 2h10v11a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6z' fill='#5e6ad2' fill-opacity='.15' stroke='#d7dadd' stroke-width='1.6' stroke-linejoin='round'/>",
    ),
    (
        "folder_open",
        "<path d='M3 6h7l2 2h9l-2 10H3z' fill='#5e6ad2' fill-opacity='.18'/><path d='M3 10h18'/>",
    ),
    (
        "force",
        "<path d='M3 12c3-7 6 7 9 0s6-7 9 0' stroke='#5e6ad2'/><circle cx='12' cy='12' r='2' fill='#5e6ad2' stroke='none'/>",
    ),
    ("forward", "<path d='M5 12h14m-6-6 6 6-6 6'/>"),
    (
        "git_branch",
        "<line x1='6' y1='3' x2='6' y2='15'/><circle cx='18' cy='6' r='3'/><circle cx='6' cy='18' r='3'/><path d='M18 9a9 9 0 0 1-9 9'/>",
    ),
    (
        "git_commit",
        "<circle cx='12' cy='12' r='3'/><path d='M3 12h6M15 12h6'/>",
    ),
    (
        "git_merge",
        "<circle cx='18' cy='18' r='3'/><circle cx='6' cy='6' r='3'/><path d='M6 21V9a9 9 0 0 0 9 9'/>",
    ),
    (
        "grid",
        "<rect x='3' y='3' width='7' height='7' rx='1'/><rect x='14' y='3' width='7' height='7' rx='1'/><rect x='3' y='14' width='7' height='7' rx='1'/><rect x='14' y='14' width='7' height='7' rx='1'/>",
    ),
    (
        "grid_plus",
        "<rect x='3' y='3' width='7' height='7' rx='1'/><rect x='14' y='3' width='7' height='7' rx='1'/><rect x='3' y='14' width='7' height='7' rx='1'/><path d='M17.5 14v7M14 17.5h7'/>",
    ),
    (
        "hand",
        "<path d='M7 11V5a1.5 1.5 0 0 1 3 0v5V4a1.5 1.5 0 0 1 3 0v6V5a1.5 1.5 0 0 1 3 0v6-4a1.5 1.5 0 0 1 3 0v8a7 7 0 0 1-7 7h-1c-3 0-5-1.5-6-4L5 15a1.7 1.7 0 0 1 2-4z'/>",
    ),
    (
        "heart",
        "<path d='M12 20s-7-4.5-9-9a5 5 0 0 1 9-3 5 5 0 0 1 9 3c-2 4.5-9 9-9 9z'/>",
    ),
    (
        "help",
        "<circle cx='12' cy='12' r='9'/><path d='M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3m.08 4h.01'/>",
    ),
    ("hexagon", "<path d='M12 3l8 4.5v9L12 21l-8-4.5v-9z'/>"),
    (
        "home",
        "<path d='m3 11 9-8 9 8v9a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z'/>",
    ),
    (
        "image",
        "<rect x='3' y='4' width='18' height='16' rx='2'/><circle cx='8.5' cy='9' r='1.5'/><path d='m21 16-5-5-8 8'/>",
    ),
    (
        "info",
        "<circle cx='12' cy='12' r='9'/><path d='M12 11v6m0-10h.01'/>",
    ),
    ("inpoint", "<path d='M6 4v16M6 4l10 8-10 8'/>"),
    (
        "laptop",
        "<rect x='4' y='4' width='16' height='12' rx='1'/><path d='M2 19h20l-2-3H4z'/>",
    ),
    (
        "layers",
        "<path d='m12 3 9 5-9 5-9-5zM3 13l9 5 9-5M3 17l9 5 9-5'/>",
    ),
    (
        "light",
        "<path d='M9 18h6m-5 3h4m-2-19a7 7 0 0 0-4 12.7c.8.5 1 1.2 1 2.3h6c0-1.1.2-1.8 1-2.3A7 7 0 0 0 12 2z'/>",
    ),
    (
        "link",
        "<path d='M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1.5 1.5M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1.5-1.5'/>",
    ),
    (
        "list",
        "<path d='M8 6h13M8 12h13M8 18h13M3.5 6h.01M3.5 12h.01M3.5 18h.01'/>",
    ),
    (
        "lock",
        "<rect x='4' y='10' width='16' height='12' rx='2'/><path d='M8 10V7a4 4 0 1 1 8 0v3'/><path d='M12 14v4'/>",
    ),
    (
        "log_in",
        "<path d='M10 4H5a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h5m4-4 4-4-4-4m4 4H9'/>",
    ),
    (
        "log_out",
        "<path d='M14 4h5a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-5M10 8 6 12l4 4M6 12h10'/>",
    ),
    (
        "magnet",
        "<path d='m6 15-4-4 6.75-6.77a7.79 7.79 0 0 1 11 11L13 22l-4-4 6.39-6.36a2.14 2.14 0 0 0-3-3L6 15'/>",
    ),
    (
        "mail",
        "<rect x='3' y='5' width='18' height='14' rx='2'/><path d='m3 7 9 6 9-6'/>",
    ),
    (
        "maximize",
        "<path d='M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3m0 18h3a2 2 0 0 0 2-2v-3M3 16v3a2 2 0 0 0 2 2h3'/>",
    ),
    ("menu", "<path d='M4 6h16M4 12h16M4 18h16'/>"),
    ("minimize", "<path d='M5 12h14'/>"),
    (
        "minimize2",
        "<rect x='4' y='4' width='16' height='16' rx='2'/><path d='M8 12h8'/>",
    ),
    ("minus", "<path d='M5 12h14'/>"),
    (
        "minus_circle",
        "<circle cx='12' cy='12' r='9'/><path d='M8 12h8'/>",
    ),
    (
        "monitor",
        "<rect x='2' y='3' width='20' height='14' rx='2'/><path d='M8 21h8m-4-4v4'/>",
    ),
    (
        "more",
        "<circle cx='5' cy='12' r='1' fill='#d7dadd'/><circle cx='12' cy='12' r='1' fill='#d7dadd'/><circle cx='19' cy='12' r='1' fill='#d7dadd'/>",
    ),
    (
        "more_horizontal",
        "<circle cx='5' cy='12' r='1.4' fill='#d7dadd' stroke='none'/><circle cx='12' cy='12' r='1.4' fill='#d7dadd' stroke='none'/><circle cx='19' cy='12' r='1.4' fill='#d7dadd' stroke='none'/>",
    ),
    (
        "more_vertical",
        "<circle cx='12' cy='5' r='1.4' fill='#d7dadd' stroke='none'/><circle cx='12' cy='12' r='1.4' fill='#d7dadd' stroke='none'/><circle cx='12' cy='19' r='1.4' fill='#d7dadd' stroke='none'/>",
    ),
    (
        "move",
        "<path d='M12 2v20M2 12h20M12 2l-3 4m3-4 3 4M22 12l-4-3m4 3-4 3M12 22l-3-4m3 4 3-4M2 12l4-3m-4 3 4 3'/>",
    ),
    (
        "music",
        "<path d='M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zm12-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0z'/>",
    ),
    ("next", "<path d='M5 5v14l10-7zM19 5v14'/>"),
    ("outpoint", "<path d='M18 4v16M18 4 8 12l10 8'/>"),
    (
        "panel_left",
        "<rect x='3' y='3' width='18' height='18' rx='2'/><path d='M9 3v18'/>",
    ),
    (
        "panel_right",
        "<rect x='3' y='3' width='18' height='18' rx='2'/><path d='M15 3v18'/>",
    ),
    (
        "particle",
        "<circle cx='12' cy='12' r='2.3' fill='#5e6ad2' stroke='none'/><circle cx='5' cy='7' r='1.1'/><circle cx='18' cy='5' r='1.3'/><circle cx='19' cy='17' r='1.1'/><circle cx='7' cy='19' r='1.3'/><path d='M12 5v4m7 0-3 2m2 6-4-2m-6 2-1 3m0-9L5 8'/>",
    ),
    (
        "paste",
        "<path d='M9 4h6v3H9zM7 5H5a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1h-2M9 12h6M9 16h6'/>",
    ),
    (
        "pause",
        "<path d='M8 5h3v14H8zM15 5h3v14h-3z' fill='#d7dadd' stroke='none'/>",
    ),
    ("pen", "<path d='M12 3v18M3 12h18'/>"),
    (
        "pencil",
        "<path d='m4 20 4-1L19 8a2 2 0 0 0-3-3L5 16zM15 6l3 3'/>",
    ),
    (
        "phone",
        "<rect x='6' y='2' width='12' height='20' rx='2'/><path d='M11 18h2'/>",
    ),
    (
        "pip",
        "<rect x='3' y='4' width='18' height='16' rx='2'/><rect x='12' y='12' width='7' height='5' rx='1'/>",
    ),
    (
        "pip_exit",
        "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='M14 14h5v4h-5zM9 10 5 6m0 0h3.5M5 6v3.5'/>",
    ),
    (
        "play",
        "<path d='m8 5 11 7-11 7z' fill='#5e6ad2' stroke='none'/>",
    ),
    (
        "plus_circle",
        "<circle cx='12' cy='12' r='9'/><path d='M12 8v8M8 12h8'/>",
    ),
    ("power", "<path d='M12 2v10M6.3 6.3a9 9 0 1 0 11.4 0'/>"),
    ("previous", "<path d='M19 5v14L9 12zM5 5v14'/>"),
    (
        "puzzle",
        "<path d='M19.4 15a1.6 1.6 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.6 1.6 0 0 0-1.8-.3 1.6 1.6 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.6 1.6 0 0 0-1-1.5 1.6 1.6 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.6 1.6 0 0 0 .3-1.8 1.6 1.6 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.6 1.6 0 0 0 1.5-1 1.6 1.6 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.6 1.6 0 0 0 1.8.3H9a1.6 1.6 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.6 1.6 0 0 0 1 1.5 1.6 1.6 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.6 1.6 0 0 0-.3 1.8V9a1.6 1.6 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.6 1.6 0 0 0-1.5 1z'/>",
    ),
    ("redo", "<path d='m15 14 5-5-5-5M20 9h-9a7 7 0 1 0 7 7v1'/>"),
    ("refresh", "<path d='M20 11a8 8 0 1 0-1.5 6M20 4v7h-7'/>"),
    (
        "repeat",
        "<path d='M17 2.5 21 6.5l-4 4M21 6.5H8a5 5 0 0 0-5 5v1M7 21.5 3 17.5l4-4M3 17.5h13a5 5 0 0 0 5-5v-1'/>",
    ),
    (
        "repeat_one",
        "<path d='M17 2.5 21 6.5l-4 4M21 6.5H8a5 5 0 0 0-5 5v1M7 21.5 3 17.5l4-4M3 17.5h13a5 5 0 0 0 5-5v-1M11 10.5l1-1v5'/>",
    ),
    ("reset", "<path d='M3 12a9 9 0 1 0 2.6-6.4M3 4v5h5'/>"),
    (
        "rewind",
        "<path d='m7 5-4 7 4 7zM19 5l-4 7 4 7z' fill='#d7dadd' stroke='none'/>",
    ),
    ("rotate", "<path d='M19 8a8 8 0 1 0 2 6M19 3v5h-5'/>"),
    (
        "save",
        "<path d='M5 3h11l4 4v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM8 3v5h7V3M8 21v-7h8v7'/>",
    ),
    (
        "scale",
        "<path d='M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5M8 16 16 8'/>",
    ),
    (
        "search",
        "<circle cx='10.5' cy='10.5' r='6.5'/><path d='m15.5 15.5 5 5'/>",
    ),
    ("send", "<path d='m22 2-7 20-4-9-9-4zM22 2 11 13'/>"),
    (
        "server",
        "<rect x='3' y='3' width='18' height='8' rx='1'/><rect x='3' y='13' width='18' height='8' rx='1'/><path d='M7 7h.01M7 17h.01'/>",
    ),
    (
        "settings",
        "<circle cx='12' cy='12' r='3'/><circle cx='12' cy='12' r='7'/><path d='M12 2v3M12 19v3M2 12h3M19 12h3M4.93 4.93l2.12 2.12M16.95 16.95l2.12 2.12M4.93 19.07l2.12-2.12M16.95 7.05l2.12-2.12'/>",
    ),
    ("shape", "<rect x='4' y='4' width='16' height='16' rx='2'/>"),
    (
        "shuffle",
        "<path d='M16 3h5v5M4 20 21 3M21 16v5h-5M15 15l6 6M4 4l5 5'/>",
    ),
    (
        "shuffle_off",
        "<path d='M16 3h5v5M21 16v5h-5M4 20 9 15M15 9l6-6M15 15l6 6M4 4l16 16'/>",
    ),
    ("skip_back", "<path d='M19 5 8 12l11 7zM5 5v14'/>"),
    ("skip_forward", "<path d='M5 5l11 7-11 7zM19 5v14'/>"),
    (
        "sliders",
        "<path d='M4 6h10M18 6h2M4 12h2M10 12h10M4 18h8M16 18h4'/><circle cx='16' cy='6' r='2'/><circle cx='8' cy='12' r='2'/><circle cx='14' cy='18' r='2'/>",
    ),
    (
        "sort",
        "<path d='M7 4v16m0-16-3 3m3-3 3 3M17 20V4m0 16-3-3m3 3 3-3'/>",
    ),
    (
        "spark",
        "<path d='M12 2 14.4 9.6 22 12l-7.6 2.4L12 22l-2.4-7.6L2 12l7.6-2.4z' fill='#5e6ad2' fill-opacity='.26'/>",
    ),
    (
        "sparkle",
        "<path d='m12 3 1.9 5.8a2 2 0 0 0 1.3 1.3L21 12l-5.8 1.9a2 2 0 0 0-1.3 1.3L12 21l-1.9-5.8a2 2 0 0 0-1.3-1.3L3 12l5.8-1.9a2 2 0 0 0 1.3-1.3L12 3z'/>",
    ),
    (
        "split",
        "<path d='M12 3v18M3 12h18M5 8 3 12l2 4M19 8l2 4-2 4'/>",
    ),
    (
        "square",
        "<rect x='4' y='4' width='16' height='16' rx='1'/>",
    ),
    (
        "star",
        "<path d='m12 2.5 2.9 6 6.6.9-4.8 4.6 1.2 6.5-5.9-3.2-5.9 3.2 1.2-6.5L2.5 9.4l6.6-.9z'/>",
    ),
    ("step_next", "<path d='m7 5 8 7-8 7zM19 5v14'/>"),
    ("step_prev", "<path d='m17 5-8 7 8 7zM5 5v14'/>"),
    (
        "stop",
        "<rect x='6' y='6' width='12' height='12' rx='1.5' fill='#d9dcdf' stroke='none'/>",
    ),
    (
        "table",
        "<rect x='3' y='4' width='18' height='16' rx='1'/><path d='M3 10h18M3 15h18M9 4v16M15 4v16'/>",
    ),
    (
        "terminal",
        "<rect x='2' y='4' width='20' height='16' rx='2'/><path d='m6 9 3 3-3 3m6 0h6'/>",
    ),
    (
        "trash",
        "<path d='M3 6h18M8 6V4h8v2M6 6l1 14a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-14'/>",
    ),
    (
        "tree_branch",
        "<path d='M5 2v20M5 7h7' stroke='#7d858c'/><path d='M12 3h9l-3 4h-6z' fill='#5e6ad2' fill-opacity='.24'/>",
    ),
    (
        "tree_end",
        "<path d='M5 2v11q0 4 4 4h3' stroke='#7d858c'/><path d='M12 14h9l-3 4h-6z' fill='#5e6ad2' fill-opacity='.24'/>",
    ),
    ("triangle", "<path d='M12 4 21 20H3z'/>"),
    ("type", "<path d='M4 7V5h16v2M12 5v14M9 19h6'/>"),
    ("undo", "<path d='M9 14 4 9l5-5M4 9h9a7 7 0 1 1-7 7v1'/>"),
    (
        "unlink",
        "<path d='M8 6 18 16M6 18l-2-2a4 4 0 0 1 0-6l3-3a4 4 0 0 1 5.5 0M14 18l3 3a4 4 0 0 0 0-6l-3-3a4 4 0 0 0-5.5 0'/>",
    ),
    (
        "unlock",
        "<rect x='4' y='10' width='16' height='12' rx='2'/><path d='M8 10V7a4 4 0 0 1 7.7-1.5'/><path d='M12 14v4'/>",
    ),
    (
        "upload",
        "<path d='M12 16V4m-5 5 5-5 5 5M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4'/>",
    ),
    (
        "video",
        "<rect x='2' y='5' width='14' height='14' rx='2'/><path d='m16 10 6-3v10l-6-3z'/>",
    ),
    (
        "volume",
        "<path d='M4 9v6h4l5 4V5L8 9zM16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11'/>",
    ),
    (
        "volume_mute",
        "<path d='M4 9v6h4l5 4V5L8 9zM17 9l5 6m0-6-5 6'/>",
    ),
    ("warning", "<path d='m12 3 10 18H2zM12 9v5m0 3h.01'/>"),
    ("wave", "<path d='M3 12c2-6 4-6 6 0s4 6 6 0 4-6 6 0'/>"),
    (
        "wifi",
        "<path d='M2 8.5a15 15 0 0 1 20 0M5 12a10 10 0 0 1 14 0M8.5 15.5a5 5 0 0 1 7 0M12 19h.01'/>",
    ),
    (
        "wrench",
        "<path d='M14 6a4 4 0 0 0-5 5L3 17l4 4 6-6a4 4 0 0 0 5-5l-3 3-3-3z'/>",
    ),
    (
        "x_circle",
        "<circle cx='12' cy='12' r='9'/><path d='m9 9 6 6m0-6-6 6'/>",
    ),
    (
        "zoom_in",
        "<circle cx='10.5' cy='10.5' r='6.5'/><path d='m15.5 15.5 5 5M10.5 7.5v6M7.5 10.5h6'/>",
    ),
    (
        "zoom_out",
        "<circle cx='10.5' cy='10.5' r='6.5'/><path d='m15.5 15.5 5 5M7.5 10.5h6'/>",
    ),
];

/// Clamp a hostile or oversized pixel request into a safe range so callers can
/// pass arbitrary `u32` values without producing absurd markup.
fn clamp_size(size: u32) -> u32 {
    size.clamp(MIN_ICON_SIZE, MAX_ICON_SIZE)
}

/// Returns SVG markup for a named Ame icon, using a consistent 24px stroke grid.
pub fn svg(name: &str, size: u32) -> Option<String> {
    let (_, paths) = PATHS.iter().find(|(candidate, _)| *candidate == name)?;
    let size = clamp_size(size);
    Some(format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'><g fill='none' stroke='#d7dadd' stroke-width='1.9' stroke-linecap='round' stroke-linejoin='round'>{paths}</g></svg>"
    ))
}

/// Returns a monochrome variant of a built-in icon in the requested RGB color.
/// Existing palette colors inside a glyph are replaced too, so a tinted icon
/// does not retain an unrelated accent-colored detail.
pub fn svg_with_color(name: &str, size: u32, color: &str) -> Result<String, String> {
    if !is_hex_color(color) {
        return Err("icon color must use #RRGGBB".to_owned());
    }
    let (_, paths) = PATHS
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .ok_or_else(|| format!("unknown Ame icon `{name}`"))?;
    let size = clamp_size(size);
    let paths = replace_hex_literals(paths, color);
    Ok(format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'><g fill='none' stroke='{color}' stroke-width='1.9' stroke-linecap='round' stroke-linejoin='round'>{paths}</g></svg>"
    ))
}

/// Returns a monochrome variant of a built-in icon tinted with an RGBA color.
/// Used by the renderer to match icon buttons to their surrounding text color.
/// The alpha channel is honored through SVG `fill-opacity` on the glyph group.
pub fn svg_tinted(name: &str, size: u32, rgba: [u8; 4]) -> Option<String> {
    let [r, g, b, a] = rgba;
    let source = svg_with_color(name, size, &format!("#{r:02X}{g:02X}{b:02X}")).ok()?;
    if a == 255 {
        return Some(source);
    }
    // Scale the group opacity so tinted icons can fade with disabled states.
    let alpha = format!("{:.3}", f32::from(a) / 255.0);
    Some(source.replacen(
        "<g fill='none'",
        &format!("<g opacity='{alpha}' fill='none'"),
        1,
    ))
}

fn is_hex_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn replace_hex_literals(markup: &str, color: &str) -> String {
    let mut output = String::with_capacity(markup.len());
    let mut chars = markup.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if ch == '#' {
            let end = index + 7;
            let candidate = markup.get(index..end);
            if candidate.is_some_and(|value| {
                value.len() == 7 && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
            }) {
                output.push_str(color);
                while chars
                    .peek()
                    .is_some_and(|(next_index, _)| *next_index < end)
                {
                    chars.next();
                }
                continue;
            }
        }
        output.push(ch);
    }
    output
}

/// Names available to `.ame` and Rust callers, in stable sorted order.
pub fn names() -> impl Iterator<Item = &'static str> {
    PATHS.iter().map(|(name, _)| *name)
}
