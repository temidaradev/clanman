//! Linux: a `.desktop` entry and icon for the window's app id, so the compositor's
//! taskbar, switcher and launcher show Clanman's name and icon instead of a generic
//! one. Release tarballs, `clanman update` and Nix don't install one, so the app
//! writes it into `~/.local/share` on start, and again only when it changes (a new
//! install path, such as a Nix store path after an update).

pub const APP_ID: &str = "dev.clanman.Clanman";

#[cfg(target_os = "linux")]
pub fn register() {
    if let Err(err) = write_files() {
        tracing::warn!(%err, "could not register the Clanman desktop entry");
    }
}

#[cfg(not(target_os = "linux"))]
pub fn register() {}

#[cfg(target_os = "linux")]
fn write_files() -> std::io::Result<()> {
    const ICON: &str = include_str!("../assets/dev.clanman.Clanman.svg");

    let Some(data) = dirs::data_dir() else {
        return Ok(());
    };
    let exe = std::env::current_exe()?;
    // Nix packages install their own wrapped `.desktop` entry; writing the unwrapped
    // `/nix/store/.../.clanman-desktop-wrapped` binary into `~/.local/share` would
    // bypass the wrapper's library/PATH setup.
    if exe.starts_with("/nix/store") {
        return Ok(());
    }
    let entry = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Clanman\n\
         GenericName=AI Agent Sessions\n\
         Comment=Run and watch AI coding agents in persistent sessions\n\
         Exec={exec}\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Development;\n\
         StartupWMClass={APP_ID}\n",
        exec = desktop_exec_quote(&exe.to_string_lossy()),
    );

    write_if_changed(
        &data
            .join("icons/hicolor/scalable/apps")
            .join(format!("{APP_ID}.svg")),
        ICON,
    )?;
    write_if_changed(
        &data.join("applications").join(format!("{APP_ID}.desktop")),
        &entry,
    )
}

#[cfg(target_os = "linux")]
fn write_if_changed(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == contents) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, contents)
}

/// Quotes an `Exec=` program path per the Desktop Entry spec when it needs it.
/// The spec unescapes the value as a string first (`\\` → `\`), then applies its
/// quoting rules, so the backslash a quoted `"`, `` ` ``, `$` or `\` needs is doubled.
#[cfg(any(target_os = "linux", test))]
fn desktop_exec_quote(path: &str) -> String {
    let plain = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c));
    if plain {
        return path.to_string();
    }
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::desktop_exec_quote;

    #[test]
    fn plain_paths_stay_bare() {
        assert_eq!(
            desktop_exec_quote("/nix/store/abc-clanman-desktop-0.1.4/bin/clanman-desktop"),
            "/nix/store/abc-clanman-desktop-0.1.4/bin/clanman-desktop"
        );
    }

    #[test]
    fn special_characters_are_quoted_and_escaped() {
        assert_eq!(
            desktop_exec_quote("/home/a b/$x/100%/clanman-desktop"),
            "\"/home/a b/\\\\$x/100%%/clanman-desktop\""
        );
    }
}
