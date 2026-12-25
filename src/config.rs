use std::path::PathBuf;

use crate::anim::SleepVariant;
use crate::pet::{PetCoat, PetSpecies};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepMode {
    Auto,
    Donut,
    SupermanSploot,
    DreamTwitch,
}

impl SleepMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SleepMode::Auto => "auto",
            SleepMode::Donut => "donut",
            SleepMode::SupermanSploot => "superman",
            SleepMode::DreamTwitch => "dream",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "donut" => SleepMode::Donut,
            "superman" => SleepMode::SupermanSploot,
            "dream" => SleepMode::DreamTwitch,
            _ => SleepMode::Auto,
        }
    }

    pub fn forced_variant(self) -> Option<SleepVariant> {
        match self {
            SleepMode::Auto => None,
            SleepMode::Donut => Some(SleepVariant::Donut),
            SleepMode::SupermanSploot => Some(SleepVariant::SupermanSploot),
            SleepMode::DreamTwitch => Some(SleepVariant::DreamTwitch),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorStyle {
    MacArrow,
    IPadDot,
    WindowsDefault,
}

impl CursorStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            CursorStyle::MacArrow => "mac_arrow",
            CursorStyle::IPadDot => "ipad_dot",
            CursorStyle::WindowsDefault => "windows_default",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "ipad_dot" => CursorStyle::IPadDot,
            "windows_default" => CursorStyle::WindowsDefault,
            _ => CursorStyle::MacArrow,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizePreset {
    Small,
    Medium,
    Large,
    ExtraLarge,
}

impl SizePreset {
    pub fn scale(self) -> f32 {
        match self {
            SizePreset::Small => 36.0,
            SizePreset::Medium => 48.0,
            SizePreset::Large => 62.0,
            SizePreset::ExtraLarge => 76.0,
        }
    }

    pub fn offset(self) -> (f32, f32) {
        match self {
            SizePreset::Small => (42.0, 62.0),
            SizePreset::Medium => (54.0, 78.0),
            SizePreset::Large => (66.0, 96.0),
            SizePreset::ExtraLarge => (78.0, 112.0),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SizePreset::Small => "small",
            SizePreset::Medium => "medium",
            SizePreset::Large => "large",
            SizePreset::ExtraLarge => "xlarge",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "small" => SizePreset::Small,
            "large" => SizePreset::Large,
            "xlarge" => SizePreset::ExtraLarge,
            _ => SizePreset::Medium,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub coat: PetCoat,
    pub last_cat: PetCoat,
    pub last_dog: PetCoat,
    pub size: SizePreset,
    pub cursor_style: CursorStyle,
    pub sleep_mode: SleepMode,
    pub sound_enabled: bool,
    pub typing_react: bool,
    pub hide_fullscreen: bool,
    pub show_bones: bool,
    pub paused: bool,
    pub unlocked_laowu: bool,
    pub switches_since_laowu: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            coat: PetCoat::OrangeCat,
            last_cat: PetCoat::OrangeCat,
            last_dog: PetCoat::CorgiDog,
            size: SizePreset::Medium,
            cursor_style: CursorStyle::MacArrow,
            sleep_mode: SleepMode::Auto,
            sound_enabled: false,
            typing_react: true,
            hide_fullscreen: true,
            show_bones: false,
            paused: false,
            unlocked_laowu: false,
            switches_since_laowu: 0,
        }
    }
}

impl AppConfig {
    pub fn set_coat(&mut self, coat: PetCoat) {
        self.coat = coat;
        match coat {
            PetCoat::OrangeCat | PetCoat::TabbyCat => self.last_cat = coat,
            PetCoat::HuskyDog | PetCoat::CorgiDog => self.last_dog = coat,
            PetCoat::LaoWuCat => {
                self.unlocked_laowu = true;
                self.switches_since_laowu = 0;
            }
        }
    }

    /// Toggles between Cat and Dog with a ~15% hidden Easter Egg chance (plus 10-switch pity)
    /// to summon the legendary 老吴猫!
    pub fn toggle_species(&mut self) -> PetCoat {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let roll = ((nanos ^ (self.switches_since_laowu.wrapping_mul(2654435761))) % 100) as u32;
        self.toggle_species_with_roll(roll)
    }

    pub fn toggle_species_with_roll(&mut self, roll_0_to_99: u32) -> PetCoat {
        // If currently Lao Wu Cat, next toggle cleanly switches back to Dog (no infinite loop!)
        if self.coat == PetCoat::LaoWuCat {
            let next = self.last_dog;
            self.set_coat(next);
            return next;
        }

        self.switches_since_laowu += 1;
        // 15% chance per switch, guaranteed by the 10th switch so users reliably discover the Easter Egg!
        if roll_0_to_99 < 15 || self.switches_since_laowu >= 10 {
            self.set_coat(PetCoat::LaoWuCat);
            return PetCoat::LaoWuCat;
        }

        let next = match self.coat.species() {
            PetSpecies::Cat => self.last_dog,
            PetSpecies::Dog => self.last_cat,
        };
        self.set_coat(next);
        next
    }

    pub fn config_path() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .map(|p| p.join("PetCursor").join("settings.ini"))
        }
        #[cfg(target_os = "macos")]
        {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| {
                    p.join("Library")
                        .join("Application Support")
                        .join("PetCursor")
                        .join("settings.ini")
                })
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            None
        }
    }

    pub fn load() -> Self {
        let mut cfg = Self::default();
        let Some(path) = Self::config_path() else {
            return cfg;
        };
        let Ok(content) = std::fs::read_to_string(path) else {
            return cfg;
        };
        for line in content.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "coat" => cfg.set_coat(coat_from_str(v)),
                "last_cat" => cfg.last_cat = coat_from_str(v),
                "last_dog" => cfg.last_dog = coat_from_str(v),
                "size" => cfg.size = SizePreset::from_str(v),
                "cursor_style" => cfg.cursor_style = CursorStyle::from_str(v),
                "sleep_mode" => cfg.sleep_mode = SleepMode::from_str(v),
                "sound_enabled" => cfg.sound_enabled = v == "true",
                "typing_react" => cfg.typing_react = v != "false",
                "hide_fullscreen" => cfg.hide_fullscreen = v != "false",
                "show_bones" => cfg.show_bones = v == "true",
                "unlocked_laowu" => cfg.unlocked_laowu = v == "true",
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let body = format!(
            "coat={}\nlast_cat={}\nlast_dog={}\nsize={}\ncursor_style={}\nsleep_mode={}\nsound_enabled={}\ntyping_react={}\nhide_fullscreen={}\nshow_bones={}\nunlocked_laowu={}\n",
            coat_to_str(self.coat),
            coat_to_str(self.last_cat),
            coat_to_str(self.last_dog),
            self.size.as_str(),
            self.cursor_style.as_str(),
            self.sleep_mode.as_str(),
            self.sound_enabled,
            self.typing_react,
            self.hide_fullscreen,
            self.show_bones,
            self.unlocked_laowu,
        );
        let _ = std::fs::write(path, body);
    }
}

fn coat_to_str(c: PetCoat) -> &'static str {
    match c {
        PetCoat::OrangeCat => "orange_cat",
        PetCoat::TabbyCat => "tabby_cat",
        PetCoat::HuskyDog => "husky_dog",
        PetCoat::CorgiDog => "corgi_dog",
        PetCoat::LaoWuCat => "laowu_cat",
    }
}

fn coat_from_str(s: &str) -> PetCoat {
    match s {
        "tabby_cat" => PetCoat::TabbyCat,
        "husky_dog" | "shiba_dog" => PetCoat::HuskyDog,
        "corgi_dog" | "brown_dog" => PetCoat::CorgiDog,
        "laowu_cat" => PetCoat::LaoWuCat,
        _ => PetCoat::OrangeCat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laowu_easter_egg_triggers_on_roll_and_pity_and_exits_cleanly() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.coat, PetCoat::OrangeCat);
        assert!(!cfg.unlocked_laowu);

        // Low roll (< 15) immediately summons Lao Wu Cat and unlocks it
        let c = cfg.toggle_species_with_roll(7);
        assert_eq!(c, PetCoat::LaoWuCat);
        assert_eq!(c.speech_text(), "老吴!");
        assert!(cfg.unlocked_laowu);

        // Toggling again from Lao Wu Cat cleanly returns to Dog
        let back = cfg.toggle_species_with_roll(5);
        assert_eq!(back, PetCoat::CorgiDog);

        // High rolls (>= 15) eventually guarantee Lao Wu Cat on the 10th switch (pity)
        let mut saw_laowu = false;
        for _ in 0..10 {
            if cfg.toggle_species_with_roll(88) == PetCoat::LaoWuCat {
                saw_laowu = true;
                break;
            }
        }
        assert!(saw_laowu);
    }
}

/// Checks / toggles Windows per-user autostart under HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
#[cfg(target_os = "windows")]
pub mod autostart {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "PetCursor";

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    pub fn is_enabled() -> bool {
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            let sub = wide(RUN_KEY);
            if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey)
                != ERROR_SUCCESS
            {
                return false;
            }
            let val = wide(VALUE_NAME);
            let mut ty = 0u32;
            let mut len = 0u32;
            let ok = RegQueryValueExW(
                hkey,
                val.as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                std::ptr::null_mut(),
                &mut len,
            ) == ERROR_SUCCESS
                && len > 2;
            RegCloseKey(hkey);
            ok
        }
    }

    pub fn set_enabled(enable: bool) -> bool {
        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            let sub = wide(RUN_KEY);
            if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_WRITE, &mut hkey)
                != ERROR_SUCCESS
            {
                return false;
            }
            let val = wide(VALUE_NAME);
            let ok = if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"", exe.display());
                    let data = wide(&cmd);
                    let bytes = (data.len() * 2) as u32;
                    RegSetValueExW(
                        hkey,
                        val.as_ptr(),
                        0,
                        REG_SZ,
                        data.as_ptr() as *const u8,
                        bytes,
                    ) == ERROR_SUCCESS
                } else {
                    false
                }
            } else {
                let res = RegDeleteValueW(hkey, val.as_ptr());
                res == ERROR_SUCCESS || res == 2
            };
            RegCloseKey(hkey);
            ok
        }
    }
}

/// Checks / toggles macOS per-user LaunchAgent autostart under ~/Library/LaunchAgents.
#[cfg(target_os = "macos")]
pub mod autostart {
    use std::path::PathBuf;

    fn plist_path() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("LaunchAgents")
                .join("com.petcursor.app.plist")
        })
    }

    pub fn is_enabled() -> bool {
        plist_path().map(|p| p.exists()).unwrap_or(false)
    }

    pub fn set_enabled(enable: bool) -> bool {
        let Some(path) = plist_path() else {
            return false;
        };
        if !enable {
            return std::fs::remove_file(path).is_ok();
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.petcursor.app</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
            exe.display()
        );
        std::fs::write(path, xml).is_ok()
    }
}
