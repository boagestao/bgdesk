//! BGDesk: finds the wallpaper of the logged in user.
//!
//! The installed server is started by a system service and does not know the user's desktop:
//! `XDG_CURRENT_DESKTOP`, on which the `wallpaper` crate relies, is missing there. So this looks
//! for the running program that draws the wallpaper, and asks for it with its environment.

use hbb_common::{anyhow::anyhow, bail, libc, ResultType};
use std::{
    collections::HashMap,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};

/// The image on the desktop of the current user.
pub fn path() -> ResultType<PathBuf> {
    let processes = Process::all();
    // Dedicated wallpaper programs come first, they also run on top of a desktop.
    let finders: [(&[&str], fn(&Process) -> ResultType<PathBuf>); 13] = [
        (&["swaybg"], swaybg),
        (&["hyprpaper"], hyprpaper),
        (&["awww-daemon"], |p| swww(p, "awww")),
        (&["swww-daemon"], |p| swww(p, "swww")),
        (&["quickshell"], omarchy),
        (&["plasmashell"], kde),
        (&["cinnamon"], cinnamon),
        (&["xfdesktop"], xfce),
        (&["cosmic-bg"], cosmic),
        (&["pcmanfm", "pcmanfm-qt"], pcmanfm),
        (&["dde-desktop", "dde-shell"], |p| {
            let schema = "com.deepin.wrap.gnome.desktop.background";
            gsettings_wallpaper(p, schema, "picture-uri")
        }),
        (&["mate-settings-daemon"], |p| {
            gsettings_wallpaper(p, "org.mate.background", "picture-filename")
        }),
        (
            &["gnome-shell", "gala", "budgie-wm", "unity-settings-daemon"],
            gnome,
        ),
    ];
    let mut error = None;
    for (names, find) in finders {
        let found = processes
            .iter()
            .filter(|p| names.iter().any(|name| p.is(name)))
            .max_by_key(|p| p.pid);
        let Some(process) = found else { continue };
        match find(process).and_then(|path| resolve(&path)) {
            Ok(path) => return Ok(path),
            Err(e) => {
                error.get_or_insert(anyhow!("{}: {}", names[0], e));
            }
        }
    }
    Err(error.unwrap_or_else(|| anyhow!("unsupported desktop")))
}

struct Process {
    pid: u32,
    comm: String,
    args: Vec<String>,
    env: HashMap<String, String>,
}

impl Process {
    fn all() -> Vec<Self> {
        let uid = unsafe { libc::geteuid() };
        let Ok(dir) = fs::read_dir("/proc") else {
            return Vec::new();
        };
        dir.flatten()
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse().ok()?;
                (entry.metadata().ok()?.uid() == uid).then(|| Self::read(pid, &entry.path()))?
            })
            .collect()
    }

    fn read(pid: u32, dir: &Path) -> Option<Self> {
        let strings = |name| -> Option<Vec<String>> {
            let bytes = fs::read(dir.join(name)).ok()?;
            Some(
                bytes
                    .split(|b| *b == 0)
                    .map(|s| String::from_utf8_lossy(s).into_owned())
                    .collect(),
            )
        };
        Some(Self {
            pid,
            comm: fs::read_to_string(dir.join("comm")).ok()?.trim().to_owned(),
            args: strings("cmdline")?,
            env: strings("environ")?
                .iter()
                .filter_map(|s| s.split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        })
    }

    fn is(&self, name: &str) -> bool {
        // The kernel keeps only 15 bytes of the name.
        self.comm == name[..name.len().min(15)]
            && (name.len() <= 15
                || self
                    .args
                    .first()
                    .map_or(false, |arg| arg.rsplit('/').next() == Some(name)))
    }

    fn arg(&self, names: &[&str]) -> Option<&str> {
        self.args.iter().enumerate().find_map(|(i, arg)| {
            if names.contains(&arg.as_str()) {
                return self.args.get(i + 1).map(|s| s.as_str());
            }
            let (name, value) = arg.split_once('=')?;
            names.contains(&name).then_some(value)
        })
    }

    fn var(&self, name: &str) -> Option<&str> {
        self.env
            .get(name)
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty())
    }

    fn home(&self) -> ResultType<PathBuf> {
        match self.var("HOME") {
            Some(home) => Ok(home.into()),
            None => std::env::var_os("HOME")
                .map(Into::into)
                .ok_or_else(|| anyhow!("no home directory")),
        }
    }

    fn config_dir(&self) -> ResultType<PathBuf> {
        match self.var("XDG_CONFIG_HOME") {
            Some(dir) => Ok(dir.into()),
            None => Ok(self.home()?.join(".config")),
        }
    }

    fn data_dirs(&self) -> ResultType<Vec<PathBuf>> {
        let user = match self.var("XDG_DATA_HOME") {
            Some(dir) => dir.into(),
            None => self.home()?.join(".local/share"),
        };
        let system = self
            .var("XDG_DATA_DIRS")
            .unwrap_or("/usr/local/share:/usr/share");
        Ok(std::iter::once(user)
            .chain(system.split(':').map(Into::into))
            .collect())
    }

    /// Runs a command like this process would do. The limit keeps a stuck desktop service from
    /// holding the session.
    fn output(&self, command: &str, args: &[&str]) -> ResultType<String> {
        let mut timeout = Command::new("timeout");
        timeout.arg("3").arg(command).args(args);
        timeout.env_clear().envs(&self.env);
        if self.var("DBUS_SESSION_BUS_ADDRESS").is_none() {
            if let Some(address) = std::env::var_os("DBUS_SESSION_BUS_ADDRESS") {
                timeout.env("DBUS_SESSION_BUS_ADDRESS", address);
            }
        }
        let output = timeout.output()?;
        if !output.status.success() {
            bail!("{} failed: {}", command, output.status);
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    fn expand(&self, path: &str) -> ResultType<PathBuf> {
        for prefix in ["~/", "$HOME/"] {
            if let Some(path) = path.strip_prefix(prefix) {
                return Ok(self.home()?.join(path));
            }
        }
        // A relative path only makes sense for the process that got it.
        Ok(fs::read_link(format!("/proc/{}/cwd", self.pid))
            .unwrap_or_default()
            .join(path))
    }
}

/// Turns the configured value, which may be an URI or describe several images, into one image.
fn resolve(path: &Path) -> ResultType<PathBuf> {
    let text = path.to_string_lossy();
    let path = match text.strip_prefix("file://") {
        // KDE does not escape its URIs.
        Some(plain) if Path::new(plain).exists() => plain.into(),
        Some(_) => gtk::glib::filename_from_uri(&text)?.0,
        None => path.to_owned(),
    };
    if path.is_dir() {
        return package_image(&path);
    }
    if path.extension().map_or(false, |ext| ext == "xml") {
        return slideshow_image(&fs::read_to_string(&path)?)
            .ok_or_else(|| anyhow!("no image in {:?}", path));
    }
    if !path.is_file() {
        bail!("{:?} is not a file", path);
    }
    Ok(path)
}

/// KDE wallpapers are folders with the same image in many sizes.
fn package_image(dir: &Path) -> ResultType<PathBuf> {
    let size = |path: &Path| -> Option<(u32, u32)> {
        let (w, h) = path.file_stem()?.to_str()?.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok().filter(|h| *h > 0)?))
    };
    fs::read_dir(dir.join("contents/images"))?
        .flatten()
        .map(|entry| entry.path())
        .min_by_key(|path| {
            // The usual screen shape, and then the cheapest one to decode.
            let Some((w, h)) = size(path) else {
                return (u32::MAX, u32::MAX);
            };
            let shape = (f64::from(w) / f64::from(h) - 16.0 / 9.0).abs();
            ((shape * 10.0) as u32, if w < 480 { u32::MAX } else { w })
        })
        .ok_or_else(|| anyhow!("no image in {:?}", dir))
}

/// The first image of a GNOME slideshow.
fn slideshow_image(xml: &str) -> Option<PathBuf> {
    let file = xml.split_once("<file>")?.1.split_once("</file>")?.0;
    let path = match file.split_once("<size") {
        Some((_, size)) => size.split_once('>')?.1.split_once('<')?.0,
        None => file,
    };
    Some(path.trim().replace("&amp;", "&").into())
}

/// Finds a key in an INI file. `section` gets the header without its outer brackets.
fn ini_value<'a>(text: &'a str, section: impl Fn(&str) -> bool, key: &str) -> Option<&'a str> {
    let mut matches = false;
    text.lines().map(str::trim).find_map(|line| {
        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            matches = section(header);
            return None;
        }
        let (name, value) = line.split_once('=')?;
        (matches && name.trim() == key).then(|| value.trim())
    })
}

fn gsettings(process: &Process, schema: &str, key: &str) -> ResultType<String> {
    let value = process.output("gsettings", &["get", schema, key])?;
    Ok(gsettings_string(&value))
}

// GVariant text: the quotes are double when the string has a single one.
fn gsettings_string(value: &str) -> String {
    let quote = value.chars().next().filter(|c| matches!(c, '\'' | '"'));
    let inner = quote.and_then(|q| value.strip_prefix(q)?.strip_suffix(q));
    inner
        .unwrap_or(value)
        .replace("\\'", "'")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

fn gsettings_wallpaper(process: &Process, schema: &str, key: &str) -> ResultType<PathBuf> {
    if gsettings(process, schema, "picture-options").map_or(false, |o| o == "none") {
        bail!("the desktop uses a solid color");
    }
    let path = gsettings(process, schema, key)?;
    if path.is_empty() {
        bail!("no wallpaper");
    }
    // The default value of MATE comes with this unexpanded.
    Ok(path.replace("${prefix}", "/usr").into())
}

fn cinnamon(process: &Process) -> ResultType<PathBuf> {
    let schema = "org.cinnamon.desktop.background";
    // Cinnamon 6.8 moves the wallpaper to this list and empties the old key.
    let list = gsettings(process, schema, "picture-uri-list").unwrap_or_default();
    match cinnamon_image(&list)? {
        Some(path) => Ok(path.into()),
        None => gsettings_wallpaper(process, schema, "picture-uri"),
    }
}

/// The image of the first monitor in a list like `[{'picture-uri': <'file:///a.png'>, ...}]`.
fn cinnamon_image(list: &str) -> ResultType<Option<String>> {
    let Some((_, monitor)) = list.split_once('{') else {
        return Ok(None);
    };
    let monitor = monitor
        .split_once("}")
        .map_or(monitor, |(monitor, _)| monitor);
    let value = |key: &str| {
        let (_, value) = monitor.split_once(&format!("'{}': <", key))?;
        Some(gsettings_string(value.split_once('>')?.0))
    };
    if value("picture-options").map_or(false, |o| o == "none") {
        bail!("the desktop uses a solid color");
    }
    Ok(value("picture-uri").filter(|path| !path.is_empty()))
}

fn gnome(process: &Process) -> ResultType<PathBuf> {
    let schema = "org.gnome.desktop.background";
    let scheme = gsettings(process, "org.gnome.desktop.interface", "color-scheme");
    if scheme.map_or(false, |scheme| scheme == "prefer-dark") {
        if let Ok(path) = gsettings_wallpaper(process, schema, "picture-uri-dark") {
            return Ok(path);
        }
    }
    gsettings_wallpaper(process, schema, "picture-uri")
}

fn kde(process: &Process) -> ResultType<PathBuf> {
    let config = process.config_dir()?;
    let applets = fs::read_to_string(config.join("plasma-org.kde.plasma.desktop-appletsrc"))
        .unwrap_or_default();
    let activity = fs::read_to_string(config.join("kactivitymanagerdrc")).unwrap_or_default();
    let activity = ini_value(&activity, |s| s == "main", "currentActivity");
    if let Some(image) = kde_image(&applets, activity)? {
        return Ok(image.into());
    }
    // Nothing is stored until the user changes the wallpaper of the theme.
    let globals = fs::read_to_string(config.join("kdeglobals")).unwrap_or_default();
    let theme = ini_value(&globals, |s| s == "KDE", "LookAndFeelPackage")
        .unwrap_or("org.kde.breeze.desktop");
    let dirs = process.data_dirs()?;
    let name = dirs
        .iter()
        .find_map(|dir| {
            let dir = dir.join("plasma/look-and-feel").join(theme);
            let defaults = fs::read_to_string(dir.join("contents/defaults")).ok()?;
            ini_value(&defaults, |s| s == "Wallpaper", "Image").map(str::to_owned)
        })
        .unwrap_or_else(|| "Next".to_owned());
    dirs.iter()
        .map(|dir| dir.join("wallpapers").join(&name))
        .find(|path| path.exists())
        .ok_or_else(|| anyhow!("no default wallpaper"))
}

/// The image of the first screen in the current activity, if one was chosen.
fn kde_image<'a>(applets: &'a str, activity: Option<&str>) -> ResultType<Option<&'a str>> {
    let mut desktops: Vec<&str> = Vec::new();
    for line in applets.lines() {
        let id = line
            .trim()
            .strip_prefix("[Containments][")
            .and_then(|s| s.strip_suffix(']'));
        if let Some(id) = id.filter(|id| !id.contains('[')) {
            desktops.push(id);
        }
    }
    let value = |id: &str, group: &str, key: &str| {
        let section = format!("Containments][{}{}", id, group);
        ini_value(applets, |s| s == section, key)
    };
    // The others are panels.
    desktops.retain(|id| value(id, "", "formfactor").map_or(true, |f| f == "0"));
    let Some(id) = desktops.into_iter().min_by_key(|id| {
        let other_activity = activity.is_some()
            && value(id, "", "activityId").map_or(false, |a| Some(a) != activity);
        let screen = value(id, "", "lastScreen").and_then(|s| s.parse::<u32>().ok());
        (other_activity, screen.unwrap_or(u32::MAX))
    }) else {
        return Ok(None);
    };
    let plugin = value(id, "", "wallpaperplugin").unwrap_or("org.kde.image");
    let image = value(id, &format!("][Wallpaper][{}][General", plugin), "Image");
    if image.is_none() && plugin != "org.kde.image" {
        bail!("unsupported wallpaper type {}", plugin);
    }
    Ok(image.filter(|image| !image.is_empty()))
}

fn xfce(process: &Process) -> ResultType<PathBuf> {
    let list = process
        .output(
            "xfconf-query",
            &["--channel", "xfce4-desktop", "--list", "--verbose"],
        )
        .unwrap_or_default();
    // Monitors that are gone keep their settings.
    let monitors = process.output("xrandr", &["--listactivemonitors"]);
    if let Some(path) = xfce_image(&list, &monitors.unwrap_or_default()) {
        return Ok(path.into());
    }
    // Nothing is stored until the user changes the default of xfdesktop.
    [
        "xfce-x.svg",
        "xfce-leaves.svg",
        "xfce-shapes.svg",
        "xfce-verticals.png",
        "xfce-teal.jpg",
    ]
    .iter()
    .map(|name| Path::new("/usr/share/backgrounds/xfce").join(name))
    .find(|path| path.is_file())
    .ok_or_else(|| anyhow!("no wallpaper"))
}

fn xfce_image<'a>(list: &'a str, monitors: &str) -> Option<&'a str> {
    let monitors: Vec<_> = monitors
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().last())
        .map(|name| format!("/monitor{}/", name))
        .collect();
    list.lines()
        .filter_map(|line| {
            let (property, path) = line.split_once(char::is_whitespace)?;
            let path = path.trim();
            (property.ends_with("/last-image") && path.starts_with('/')).then_some((property, path))
        })
        .min_by_key(|(property, _)| {
            let monitor = monitors.iter().position(|m| property.contains(m.as_str()));
            (
                monitor.unwrap_or(usize::MAX),
                !property.contains("/workspace0/"),
            )
        })
        .map(|(_, path)| path)
}

fn cosmic(process: &Process) -> ResultType<PathBuf> {
    let file = "cosmic/com.system76.CosmicBackground/v1/all";
    let config = fs::read_to_string(process.config_dir()?.join(file))
        .or_else(|_| fs::read_to_string(Path::new("/usr/share").join(file)))?;
    let path = config
        .split_once("Path(\"")
        .and_then(|(_, path)| path.split_once('"'))
        .map(|(path, _)| path);
    Ok(path.ok_or_else(|| anyhow!("no wallpaper"))?.into())
}

/// LXDE and LXQt.
fn pcmanfm(process: &Process) -> ResultType<PathBuf> {
    let config = process.config_dir()?;
    let profile = process.arg(&["--profile", "-p"]);
    let (file, section, key) = if process.is("pcmanfm") {
        let profile = profile.or(process.var("DESKTOP_SESSION")).unwrap_or("LXDE");
        let file = format!("pcmanfm/{}/desktop-items-0.conf", profile);
        (file, "*", "wallpaper")
    } else {
        let file = format!("pcmanfm-qt/{}/settings.conf", profile.unwrap_or("default"));
        (file, "Desktop", "Wallpaper")
    };
    let text = fs::read_to_string(config.join(file))?;
    let path = ini_value(&text, |s| s == section, key).filter(|path| !path.is_empty());
    process.expand(path.ok_or_else(|| anyhow!("no wallpaper"))?)
}

fn swaybg(process: &Process) -> ResultType<PathBuf> {
    let image = process.arg(&["-i", "--image"]);
    process.expand(image.ok_or_else(|| anyhow!("the desktop uses a solid color"))?)
}

fn swww(process: &Process, client: &str) -> ResultType<PathBuf> {
    let output = process.output(client, &["query"])?;
    let image = output.lines().find_map(|line| line.split_once("image: "));
    Ok(image.ok_or_else(|| anyhow!("no wallpaper"))?.1.into())
}

fn hyprpaper(process: &Process) -> ResultType<PathBuf> {
    // Missing between the versions 0.8.0 and the second one of its protocol.
    let active = process.output("hyprctl", &["hyprpaper", "listactive"]);
    if let Some(path) = active.as_deref().ok().and_then(hyprpaper_active) {
        return Ok(path.into());
    }
    let file = match process.arg(&["-c", "--config"]) {
        Some(file) => process.expand(file)?,
        None => process.config_dir()?.join("hypr/hyprpaper.conf"),
    };
    let config = fs::read_to_string(file)?;
    process.expand(hyprpaper_config(&config).ok_or_else(|| anyhow!("no wallpaper"))?)
}

// `DP-1 = /path` or, since 0.8, `DP-1: /path`.
fn hyprpaper_active(output: &str) -> Option<&str> {
    output
        .lines()
        .filter(|line| !line.starts_with("error"))
        .find_map(|line| Some(&line[line.find(" /")? + 1..]))
}

// `wallpaper = DP-1, contain:/path` or, since 0.8, `path = /path` in a `wallpaper` block.
fn hyprpaper_config(config: &str) -> Option<&str> {
    config.lines().find_map(|line| {
        let (key, value) = line
            .split_once('#')
            .map_or(line, |(l, _)| l)
            .split_once('=')?;
        let path = match key.trim() {
            "wallpaper" => value.split_once(',')?.1.trim(),
            "path" => value.trim(),
            _ => return None,
        };
        let path = ["contain:", "tile:"]
            .iter()
            .find_map(|mode| path.strip_prefix(mode))
            .unwrap_or(path);
        (!path.is_empty()).then_some(path)
    })
}

/// The Omarchy shell draws the wallpaper itself; its older versions use swaybg.
fn omarchy(process: &Process) -> ResultType<PathBuf> {
    if !process.args.iter().any(|arg| arg.contains("omarchy")) {
        bail!("unknown shell");
    }
    Ok(process
        .home()?
        .join(".local/state/omarchy/current/background"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_gsettings_values() {
        assert_eq!(gsettings_string("'file:///a%20b.png'"), "file:///a%20b.png");
        assert_eq!(
            gsettings_string(r#""/home/d'avila.png""#),
            "/home/d'avila.png"
        );
        assert_eq!(gsettings_string("''"), "");
    }

    #[test]
    fn reads_the_first_monitor_of_cinnamon() {
        let list = "[{'connector': <'DP-1'>, 'picture-uri': <'file:///a%20b.jpg'>, \
                    'picture-options': <'zoom'>}, {'picture-uri': <'file:///c.jpg'>}]";
        let image = cinnamon_image(list).unwrap();
        assert_eq!(image.as_deref(), Some("file:///a%20b.jpg"));
        assert!(cinnamon_image(
            "[{'picture-uri': <'file:///a.jpg'>, 'picture-options': <'none'>}]"
        )
        .is_err());
        // Older versions have no list, and a new one is empty until it is migrated.
        assert_eq!(cinnamon_image("").unwrap(), None);
        assert_eq!(cinnamon_image("@aa{sv} []").unwrap(), None);
        assert_eq!(cinnamon_image("[{'picture-uri': <''>}]").unwrap(), None);
    }

    #[test]
    fn resolves_escaped_and_plain_uris() {
        let path = std::env::temp_dir().join("bgdesk é 100%25.png");
        fs::write(&path, "").unwrap();
        let plain = format!("file://{}", path.display());
        let escaped = gtk::glib::filename_to_uri(&path, None).unwrap();
        assert_ne!(plain, escaped);
        assert_eq!(resolve(Path::new(&plain)).unwrap(), path);
        assert_eq!(resolve(Path::new(escaped.as_str())).unwrap(), path);
        fs::remove_file(&path).unwrap();
        assert!(resolve(&path).is_err());
    }

    #[test]
    fn takes_the_first_image_of_a_slideshow() {
        let plain = "<background><static><file> /a&amp;b.jpg </file></static></background>";
        assert_eq!(slideshow_image(plain), Some("/a&b.jpg".into()));
        let sizes = r#"<file><size width="1" height="1">/s.jpg</size><size>/b.jpg</size></file>"#;
        assert_eq!(slideshow_image(sizes), Some("/s.jpg".into()));
        assert_eq!(slideshow_image("<background/>"), None);
    }

    #[test]
    fn finds_the_kde_image_of_the_first_screen_and_current_activity() {
        let applets = "\
[Containments][1]\nactivityId=old\nformfactor=0\nlastScreen=0\nwallpaperplugin=org.kde.image\n
[Containments][1][Wallpaper][org.kde.image][General]\nImage=/old.png\n
[Containments][2]\nformfactor=2\nlastScreen=0\nwallpaperplugin=org.kde.image\n
[Containments][2][Applets][3][General]\nImage=/applet.png\n
[Containments][4]\nactivityId=now\nformfactor=0\nlastScreen=1\nwallpaperplugin=org.kde.image\n
[Containments][4][Wallpaper][org.kde.image][General]\nImage=/second.png\n
[Containments][5]\nactivityId=now\nformfactor=0\nlastScreen=0\nwallpaperplugin=org.kde.image\n
[Containments][5][Wallpaper][org.kde.image][General]\nImage=file:///first.png\n";
        let image = |text: &str| kde_image(text, Some("now")).map(|i| i.map(str::to_owned));
        assert_eq!(
            image(applets).unwrap().as_deref(),
            Some("file:///first.png")
        );
        assert_eq!(image("").unwrap(), None);
        assert_eq!(
            image(&applets.replace("Image=file", "x=file")).unwrap(),
            None
        );
        let color = "[Containments][5]\nformfactor=0\nwallpaperplugin=org.kde.color\n";
        assert!(image(color).is_err());
    }

    #[test]
    fn prefers_the_xfce_image_of_a_connected_monitor() {
        let list = "\
/backdrop/screen0/monitorHDMI-1/workspace0/last-image  /old.png
/backdrop/screen0/monitoreDP-1/workspace0/color-style  0
/backdrop/screen0/monitoreDP-1/workspace1/last-image   /other.png
/backdrop/screen0/monitoreDP-1/workspace0/last-image   /my photo.png";
        let monitors = "Monitors: 1\n 0: +*eDP-1 1920/344x1080/194+0+0  eDP-1";
        assert_eq!(xfce_image(list, monitors), Some("/my photo.png"));
        assert_eq!(xfce_image(list, ""), Some("/old.png"));
        assert_eq!(xfce_image("", monitors), None);
    }

    #[test]
    fn reads_both_generations_of_hyprpaper() {
        assert_eq!(hyprpaper_active("DP-1 = /a b.png\n"), Some("/a b.png"));
        assert_eq!(hyprpaper_active("DP-1: /a b.png\n"), Some("/a b.png"));
        assert_eq!(hyprpaper_active("error: can't open /run/x"), None);
        let old = "preload = /p.png\n#wallpaper = ,/no.png\nwallpaper = DP-1, contain:~/a.png # x";
        assert_eq!(hyprpaper_config(old), Some("~/a.png"));
        let new = "wallpaper {\n  monitor = DP-1\n  path = ~/a.png\n  fit_mode = cover\n}";
        assert_eq!(hyprpaper_config(new), Some("~/a.png"));
    }
}
