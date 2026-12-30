//! Workspace choices affect chrome and initial instruments, never the radar transfer function.
use egui::Color32;
use serde::{Deserialize, Serialize};

pub(crate) const NEON_GREEN: Color32 = Color32::from_rgb(57, 255, 20);
pub(crate) const SIGNAL_YELLOW: Color32 = Color32::from_rgb(248, 234, 112);
pub(crate) const MIDNIGHT_ACCENT: Color32 = if cfg!(target_os = "android") { NEON_GREEN } else { SIGNAL_YELLOW };

/// Match the glyph and accessible action, including while paused on a live feed.
pub(crate) fn playback_action_color(playing: bool) -> Color32 {
    if playing { Color32::from_rgb(255, 67, 67) } else { NEON_GREEN }
}

/// Phone workspaces are independent of the desktop interface.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum PhoneLayout {
    #[default]
    #[serde(alias = "Cove")]
    Midnight,
    Arc,
    Beacon,
    Reel,
    Tandem,
}

impl PhoneLayout {
    pub const ALL: [Self; 5] = [Self::Midnight, Self::Arc, Self::Beacon, Self::Reel, Self::Tandem];

    pub fn name(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::Arc => "Arc",
            Self::Beacon => "Beacon",
            Self::Reel => "Reel",
            Self::Tandem => "Tandem",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Midnight => "Everyday radar with a thumb dock",
            Self::Arc => "Full map with a one-hand fan",
            Self::Beacon => "Places and nearby alerts first",
            Self::Reel => "Scrub radar and model forecasts",
            Self::Tandem => "Compare two scans in sync",
        }
    }

    pub fn icon(self) -> &'static str {
        use egui_phosphor::regular as ph;
        match self {
            Self::Midnight => ph::WAVES,
            Self::Arc => ph::BROADCAST,
            Self::Beacon => ph::MAP_PIN,
            Self::Reel => ph::MONITOR_PLAY,
            Self::Tandem => ph::STACK,
        }
    }

}

#[derive(Clone, Copy)]
pub struct Ink {
    pub bg: Color32,
    pub surface: Color32,
    pub accent: Color32,
    pub secondary: Color32,
    pub text: Color32,
    pub border: Color32,
    pub warning: Color32,
}
impl Ink {
    pub(crate) fn selection_green(self) -> Color32 {
        if self.bg == Color32::BLACK { NEON_GREEN } else { self.accent }
    }

    pub fn muted(self) -> Color32 {
        self.text.lerp_to_gamma(self.surface, 0.28)
    }
    pub fn selected(self) -> Color32 {
        self.surface.lerp_to_gamma(self.accent, 0.15)
    }
}
thread_local! {static ACTIVE:std::cell::Cell<Colorway>=const{std::cell::Cell::new(Colorway::Midnight)};}
pub fn active() -> Ink {
    ACTIVE.get().ink()
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Layout {
    #[default]
    Sweep,
    Almanac,
    Pulse,
    Dispatch,
    Lookout,
    Prism,
    Ascent,
    Harbor,
    Horizon,
    Beacon,
    Meridian,
    Tandem,
    Crosscheck,
    Reel,
    Briefing,
    Magnet,
    Watchtower,
    Atlas,
    Summit,
    Section,
    Pocket,
    Relay,
    Fieldbook,
    Vector,
    Stratus,
    Outlook,
    Gallery,
}
impl Layout {
    pub const PRIMARY: [Self; 8] = [
        Self::Sweep,
        Self::Almanac,
        Self::Pulse,
        Self::Dispatch,
        Self::Lookout,
        Self::Prism,
        Self::Ascent,
        Self::Harbor,
    ];
    pub fn experience(self) -> bool {
        matches!(
            self,
            Self::Sweep
                | Self::Almanac
                | Self::Pulse
                | Self::Dispatch
                | Self::Lookout
                | Self::Prism
                | Self::Ascent
        )
    }
    pub fn pins_map(self) -> bool {
        matches!(
            self,
            Self::Sweep | Self::Pulse | Self::Ascent | Self::Prism | Self::Lookout
        )
    }
    pub const ALL: [Self; 27] = [
        Self::Sweep,
        Self::Almanac,
        Self::Pulse,
        Self::Dispatch,
        Self::Lookout,
        Self::Prism,
        Self::Ascent,
        Self::Harbor,
        Self::Horizon,
        Self::Beacon,
        Self::Meridian,
        Self::Tandem,
        Self::Crosscheck,
        Self::Reel,
        Self::Briefing,
        Self::Magnet,
        Self::Watchtower,
        Self::Atlas,
        Self::Summit,
        Self::Section,
        Self::Pocket,
        Self::Relay,
        Self::Fieldbook,
        Self::Vector,
        Self::Stratus,
        Self::Outlook,
        Self::Gallery,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Sweep => "Sweep",
            Self::Almanac => "Almanac",
            Self::Pulse => "Pulse",
            Self::Dispatch => "Dispatch",
            Self::Lookout => "Lookout",
            Self::Prism => "Prism",
            Self::Ascent => "Ascent",
            Self::Harbor => "Harbor",
            Self::Horizon => "Horizon",
            Self::Beacon => "Beacon",
            Self::Meridian => "Meridian",
            Self::Tandem => "Tandem",
            Self::Crosscheck => "Crosscheck",
            Self::Reel => "Reel",
            Self::Briefing => "Briefing",
            Self::Magnet => "Magnet",
            Self::Watchtower => "Watchtower",
            Self::Atlas => "Atlas",
            Self::Summit => "Summit",
            Self::Section => "Section",
            Self::Pocket => "Pocket",
            Self::Relay => "Relay",
            Self::Fieldbook => "Fieldbook",
            Self::Vector => "Vector",
            Self::Stratus => "Stratus",
            Self::Outlook => "Outlook",
            Self::Gallery => "Gallery",
        }
    }
    pub fn audience(self) -> &'static str {
        match self {
            Self::Sweep => "Full-screen radar",
            Self::Almanac => "Local conditions",
            Self::Pulse => "Return history",
            Self::Dispatch => "Warning timeline",
            Self::Lookout => "Places & radii",
            Self::Prism => "Linked products",
            Self::Ascent => "Storm profile",
            Self::Harbor => "Original interface",
            Self::Horizon => "Map minimalists",
            Self::Beacon => "First-time users",
            Self::Meridian => "Desktop forecasters",
            Self::Tandem => "Storm spotters",
            Self::Crosscheck => "Radar analysts",
            Self::Reel => "Replay enthusiasts",
            Self::Briefing => "Emergency coordinators",
            Self::Magnet => "Multitaskers",
            Self::Watchtower => "Households and teams",
            Self::Atlas => "Travelers",
            Self::Summit => "Vertical structure explorers",
            Self::Section => "Meteorology students",
            Self::Pocket => "Compact bottom controls",
            Self::Relay => "Wide touchscreens",
            Self::Fieldbook => "Field observations",
            Self::Vector => "Power users",
            Self::Stratus => "Satellite analysts",
            Self::Outlook => "Forecast planners",
            Self::Gallery => "Shared displays",
        }
    }
    pub fn concept(self) -> &'static str {
        match self {
            Self::Sweep => "Tap a point, change products and follow the radar loop.",
            Self::Almanac => "Read surface observations beside the storm.",
            Self::Pulse => "Scrub through measured returns at one point.",
            Self::Dispatch => "Follow official bulletins alongside radar.",
            Self::Lookout => "Check alerts around your saved places.",
            Self::Prism => "Compare linked products side by side or with a wipe.",
            Self::Ascent => "Explore elevation scans and a vertical slice.",
            Self::Harbor => "A calm map with a permanent home for every essential.",
            Self::Horizon => "Leave the center entirely to the storm.",
            Self::Beacon => "Answer “what is moving toward me?” with plain-language controls.",
            Self::Meridian => "Keep all working instruments aligned to one side.",
            Self::Tandem => "Read intensity and motion side by side.",
            Self::Crosscheck => "Compare all four base products around the same point.",
            Self::Reel => "Make the passage of time as readable as the map.",
            Self::Briefing => "View local conditions and official information together.",
            Self::Magnet => "Build a small collection of tools around a large map.",
            Self::Watchtower => "Keep the places you care about beside the warning area.",
            Self::Atlas => "Start wide and keep the local station in reach.",
            Self::Summit => "Make the difference between intensity and altitude unmistakable.",
            Self::Section => "Read the column beneath a pinned return.",
            Self::Pocket => "Bring frequent actions to the thumb without shrinking the map.",
            Self::Relay => "Reach controls on either side of a wide screen.",
            Self::Fieldbook => {
                "Record a point and check nearby observations while watching the loop."
            }
            Self::Vector => "Fit a complete comparison desk into a single display.",
            Self::Stratus => "Compare clouds with the radar return below them.",
            Self::Outlook => "Make the pinned forecast useful without covering the storm.",
            Self::Gallery => "Let a room read the storm from several steps away.",
        }
    }
    pub fn category(self) -> &'static str {
        match self {
            Self::Sweep => "Everyday",
            Self::Almanac => "Everyday",
            Self::Pulse => "Analysis",
            Self::Dispatch => "Desk",
            Self::Lookout => "Everyday",
            Self::Prism => "Analysis",
            Self::Ascent => "Analysis",
            Self::Harbor => "Everyday",
            Self::Horizon => "Everyday",
            Self::Beacon => "Everyday",
            Self::Meridian => "Desk",
            Self::Tandem => "Analysis",
            Self::Crosscheck => "Analysis",
            Self::Reel => "Analysis",
            Self::Briefing => "Desk",
            Self::Magnet => "Desk",
            Self::Watchtower => "Everyday",
            Self::Atlas => "Everyday",
            Self::Summit => "Analysis",
            Self::Section => "Analysis",
            Self::Pocket | Self::Relay => "Everyday",
            Self::Fieldbook => "Desk",
            Self::Vector => "Desk",
            Self::Stratus => "Analysis",
            Self::Outlook => "Desk",
            Self::Gallery => "Desk",
        }
    }
    pub fn panes(self) -> usize {
        match self {
            Self::Prism | Self::Vector | Self::Crosscheck => 4,
            Self::Tandem | Self::Stratus | Self::Gallery => 2,
            _ => 1,
        }
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Colorway {
    BlueHour,
    #[default]
    #[serde(alias = "Signal")]
    Midnight,
    Dusk,
    Porcelain,
    Graphite,
    Tungsten,
    Glacier,
    Electric,
    Mist,
    FrontPage,
    Ridge,
    Orbit,
}
impl Colorway {
    pub const ALL: [Self; 12] = [
        Self::Midnight,
        Self::BlueHour,
        Self::Dusk,
        Self::Porcelain,
        Self::Graphite,
        Self::Tungsten,
        Self::Glacier,
        Self::Electric,
        Self::Mist,
        Self::FrontPage,
        Self::Ridge,
        Self::Orbit,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::BlueHour => "Blue Hour",
            Self::Dusk => "Dusk",
            Self::Porcelain => "Porcelain",
            Self::Graphite => "Graphite",
            Self::Tungsten => "Tungsten",
            Self::Glacier => "Glacier",
            Self::Electric => "Electric",
            Self::Mist => "Mist",
            Self::FrontPage => "Front Page",
            Self::Ridge => "Ridge",
            Self::Orbit => "Orbit",
        }
    }
    pub fn mood(self) -> &'static str {
        match self {
            Self::BlueHour => "Deep navy with clear, cool blue instruments.",
            Self::Midnight if cfg!(target_os = "android") => "OLED black with neon green highlights.",
            Self::Midnight => "OLED black with yellow text and neon green selections.",
            Self::Dusk => "Soft plum with a quiet lavender focus.",
            Self::Porcelain => "Crisp ivory surfaces with ocean ink.",
            Self::Graphite => "Restrained grayscale with sharp white focus.",
            Self::Tungsten => "Warm near-black with burnished amber controls.",
            Self::Glacier => "Deep marine water with ice blue highlights.",
            Self::Electric => "Saturated indigo with a bright green active state.",
            Self::Mist => "Smoked glass with a soft silver-blue outline.",
            Self::FrontPage => "Warm ivory streets with navy controls.",
            Self::Ridge => "USGS shaded relief with sage roads and moss green controls.",
            Self::Orbit => "USGS aerial imagery with pale roads and gold controls.",
        }
    }
    pub fn activate(self) {
        ACTIVE.set(self);
    }
    pub fn basemap(self) -> crate::tiles::BasemapStyle {
        use crate::tiles::BasemapStyle;
        match self {
            Self::Midnight => BasemapStyle::Obsidian,
            Self::BlueHour => BasemapStyle::Nocturne,
            Self::Dusk => BasemapStyle::Dusk,
            Self::Porcelain => BasemapStyle::Frost,
            Self::Graphite => BasemapStyle::Graphite,
            Self::Tungsten => BasemapStyle::Copper,
            Self::Glacier => BasemapStyle::Tidal,
            Self::Electric => BasemapStyle::Electric,
            Self::Mist => BasemapStyle::Mist,
            Self::FrontPage => BasemapStyle::Newsprint,
            Self::Ridge => BasemapStyle::Ridge,
            Self::Orbit => BasemapStyle::Orbit,
        }
    }

    pub fn ink(self) -> Ink {
        self.ink_for_platform(cfg!(target_os = "android"))
    }

    fn ink_for_platform(self, android: bool) -> Ink {
        let [bg, surface, accent, secondary, text, border, warning] = match self {
            Self::BlueHour => [
                0x08111E_u32,
                0x111F31_u32,
                0x8AC5FF_u32,
                0xAFCAFA_u32,
                0xF1F7FF_u32,
                0x354A62_u32,
                0xFF9085_u32,
            ],
            Self::Midnight => [
                0x000000_u32,
                0x000000_u32,
                if android { 0x39FF14 } else { 0xF8EA70 },
                if android { 0x8DFF78 } else { 0xFFDF65 },
                0xFFFFFF_u32,
                0x58636A_u32,
                0xFF968C_u32,
            ],
            Self::Dusk => [
                0x18152A_u32,
                0x28223D_u32,
                0xD2B6FF_u32,
                0xEAC6FF_u32,
                0xF7F2FF_u32,
                0x514663_u32,
                0xFFACA0_u32,
            ],
            Self::Porcelain => [
                0xEAF0F6_u32,
                0xFFFFFF_u32,
                0x005CAC_u32,
                0x345486_u32,
                0x122338_u32,
                0xAFBDCD_u32,
                0xA31C33_u32,
            ],
            Self::Graphite => [
                0x101113_u32,
                0x1E2024_u32,
                0xF4F5F6_u32,
                0xC1CBD4_u32,
                0xF6F7FA_u32,
                0x464B51_u32,
                0xFF9788_u32,
            ],
            Self::Tungsten => [
                0x17120E_u32,
                0x282019_u32,
                0xFFC576_u32,
                0xF7E4B0_u32,
                0xFFF5E5_u32,
                0x58483A_u32,
                0xFF9387_u32,
            ],
            Self::Glacier => [
                0x061820_u32,
                0x0B2733_u32,
                0x91DEFF_u32,
                0x9AB6FF_u32,
                0xE7FBFF_u32,
                0x2E5667_u32,
                0xFF9B92_u32,
            ],
            Self::Electric => [
                0x100E24_u32,
                0x211D40_u32,
                0xB2FA55_u32,
                0xB9AAFF_u32,
                0xF7F5FF_u32,
                0x4A426B_u32,
                0xFF9A9F_u32,
            ],
            Self::Mist => [
                0x0C171C_u32,
                0x192A32_u32,
                0xB6E4F5_u32,
                0xCCD8EA_u32,
                0xF1FAFD_u32,
                0x49616C_u32,
                0xFFA79C_u32,
            ],
            Self::Ridge => [
                0x111b13, 0x19281c, 0xc0e89c, 0xe8d799, 0xf5f9ea, 0x3d513f, 0xff9480,
            ],
            Self::Orbit => [
                0x10110c, 0x1c1e15, 0xf6d67a, 0xebe1ba, 0xfffef4, 0x494734, 0xff9480,
            ],
            Self::FrontPage => [
                0xF5F1E8_u32,
                0xFFFDF8_u32,
                0x193477_u32,
                0x3B4579_u32,
                0x171921_u32,
                0xB7B2A9_u32,
                0xA51B30_u32,
            ],
        }
        .map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
        Ink {
            bg,
            surface,
            accent,
            secondary,
            text,
            border,
            warning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use std::collections::HashSet;
    #[test]
    fn old_settings_keep_their_completion_and_get_sweep_midnight() {
        let s: Settings =
            serde_json::from_str(r#"{"setup_done":true,"default_site":"KRTX"}"#).unwrap();
        assert_eq!((s.layout, s.colorway), (Layout::Sweep, Colorway::Midnight));
        assert!(s.setup_done);
        assert_eq!(s.default_site, "KRTX");
        assert!(!Settings::default().setup_done);
        assert_eq!(Settings::default().layout, Layout::Sweep);
        let saved: Settings =
            serde_json::from_str(r#"{"setup_done":true,"layout":"Harbor"}"#).unwrap();
        assert!(saved.setup_done);
        assert_eq!(saved.layout, loaded_layout(Layout::Harbor));
        assert!(Layout::PRIMARY.contains(&saved.layout));
    }
    fn loaded_layout(saved: Layout) -> Layout {
        if cfg!(feature = "lightweight-viewer") {
            Layout::Sweep
        } else {
            saved
        }
    }
    #[test]
    fn midnight_loads_saved_phone_and_theme_names_without_resetting_preferences() {
        let saved: Settings = serde_json::from_str(
            r#"{"phone_layout":"Cove","colorway":"Signal","default_site":"KDGX","setup_done":true}"#,
        ).unwrap();
        assert_eq!(saved.phone_layout, PhoneLayout::Midnight);
        assert_eq!(saved.colorway, Colorway::Midnight);
        assert_eq!(saved.default_site, "KDGX");
        assert!(saved.setup_done);
        let json = serde_json::to_value(saved).unwrap();
        assert_eq!(json["phone_layout"], "Midnight");
        assert_eq!(json["colorway"], "Midnight");
        assert_eq!(json["theme"], "Midnight");
        assert_eq!(Settings::default().theme, crate::settings::Theme::Midnight);
        assert_eq!(crate::settings::Theme::default(), crate::settings::Theme::Midnight);
        let ink = Colorway::default().ink();
        assert_eq!((ink.bg, ink.surface), (Color32::BLACK, Color32::BLACK));
        assert_eq!(ink.selection_green(), NEON_GREEN);
        assert_eq!(ink.accent, MIDNIGHT_ACCENT);
        let android = Colorway::default().ink_for_platform(true);
        assert_eq!((android.bg, android.surface, android.accent), (Color32::BLACK, Color32::BLACK, NEON_GREEN));
        assert_ne!(android.secondary, SIGNAL_YELLOW);
    }

    #[test]
    fn legacy_desktop_layouts_keep_their_theme() {
        let mut pairs = HashSet::new();
        for layout in Layout::ALL {
            for colorway in Colorway::ALL {
                assert!(pairs.insert((layout.name(), colorway.name())));
                let settings = Settings {
                    layout,
                    colorway,
                    ..Default::default()
                };
                let s: Settings =
                    serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
                assert_eq!((s.layout, s.colorway), (loaded_layout(layout), colorway));
            }
        }
        assert_eq!(pairs.len(), 27 * 12);
    }
}
