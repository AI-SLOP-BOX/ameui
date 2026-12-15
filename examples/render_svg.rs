use std::error::Error;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: render_svg <input.svg> <output.png>");
        std::process::exit(1);
    }
    let svg_path = &args[1];
    let out_path = &args[2];

    let mut file = File::open(svg_path)?;
    let mut svg_data = Vec::new();
    file.read_to_end(&mut svg_data)?;

    let opt = resvg::usvg::Options::default();
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_system_fonts();
    let db = std::sync::Arc::new(db);
    let font_resolver = resvg::usvg::FontdbResolver::new(move || db);
    let resolvers = resvg::usvg::Resolvers {
        font: &font_resolver,
        ..Default::default()
    };

    let tree = resvg::usvg::Tree::from_data(&svg_data, &opt, &resolvers)?;
    let pixmap_size = tree.size().to_int_size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pixmap_size.width(), pixmap_size.height())
        .ok_or("Failed to create pixmap")?;

    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );

    pixmap.save_png(PathBuf::from(out_path))?;
    println!("Rendered SVG directly to {}", out_path);
    Ok(())
}
