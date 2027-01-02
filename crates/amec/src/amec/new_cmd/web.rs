use std::fs;
use std::path::Path;

pub(super) fn scaffold_web_project(
    name: &str,
    app_ident: &str,
    output: &Path,
    temp: &Path,
    display_name: &str,
) -> Result<(), String> {
    let main_ame = format!(
        "app {app_ident} {{\n  window {{\n    title: \"{display_name}\"\n    size: 480, 240\n    min_size: 240, 160\n  }}\n\n  view {{\n    VStack(spacing: 12) {{\n      Title(\"{display_name}\")\n      Text(\"Running in the browser through the AmeUI wasm host.\")\n    }}\n  }}\n}}\n"
    );
    let index_html = include_str!("../../../templates/web_starter/web/index.html")
        .replace("AmeWebStarter", name);
    let readme =
        include_str!("../../../templates/web_starter/README.md").replace("AmeWebStarter", name);
    let files = [
        (
            "ame.toml",
            include_str!("../../../templates/web_starter/ame.toml").to_owned(),
        ),
        ("README.md", readme),
        ("web/index.html", index_html),
        ("web/main.ame", main_ame),
    ];
    fs::create_dir(temp).map_err(|error| format!("{}: {error}", temp.display()))?;
    let result = (|| {
        for (relative, contents) in files {
            let destination = temp.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            fs::write(&destination, contents)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        fs::rename(temp, output).map_err(|error| format!("{}: {error}", output.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(temp);
    }
    result?;
    println!("Created Web project at {}", output.display());
    println!("Build web/pkg from an AmeUI checkout, then serve web/; see README.md.");
    Ok(())
}
