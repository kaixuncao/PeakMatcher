//! Central colour palette for the whole UI.
//!
//! Every surface, text and chart colour comes from here so the light and dark
//! themes stay in sync. The active palette lives in a thread-local cell: the
//! egui UI runs on a single thread, so drawing code can read the current
//! palette with `pal()` without threading a context through every helper.

use eframe::egui::Color32;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,

    // Surfaces and text.
    pub bg: Color32,
    pub card: Color32,
    pub on_accent: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub faint: Color32,
    pub subtle: Color32,
    pub subtle_hover: Color32,
    pub subtle_border: Color32,
    pub surface_teal: Color32,
    pub surface_teal_border: Color32,
    pub surface_blue: Color32,
    pub surface_blue_border: Color32,

    // Brand / header.
    pub navy: Color32,
    pub header_sub: Color32,
    pub header_chip_bg: Color32,
    pub header_chip_fg: Color32,
    pub header_dot: Color32,
    pub logo_dot: Color32,

    // Accent and status colours.
    pub accent: Color32,
    pub accent_dark: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub accent_hover: Color32,
    pub green: Color32,
    pub green_soft: Color32,
    pub green_border: Color32,
    pub amber: Color32,
    pub amber_soft: Color32,
    pub amber_border: Color32,
    pub red: Color32,
    pub red_soft: Color32,
    pub red_border: Color32,
    pub blue: Color32,
    pub blue_soft: Color32,
    pub blue_border: Color32,
    pub purple: Color32,

    // Shadows.
    pub shadow_card: Color32,
    pub shadow_dialog: Color32,

    // Charts.
    pub grid: Color32,
    pub plot_bg: Color32,
    pub axis: Color32,
    pub row_alt: Color32,
    pub track: Color32,
    pub bar_empty: Color32,
    pub bar_soft: Color32,
    pub bar_faint: Color32,
    pub bar_ramp: [Color32; 6],
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(243, 247, 250),
            card: Color32::from_rgb(255, 255, 255),
            on_accent: Color32::from_rgb(255, 255, 255),
            text: Color32::from_rgb(24, 42, 58),
            muted: Color32::from_rgb(96, 114, 130),
            border: Color32::from_rgb(220, 229, 236),
            faint: Color32::from_rgb(246, 249, 251),
            subtle: Color32::from_rgb(238, 243, 247),
            subtle_hover: Color32::from_rgb(226, 233, 239),
            subtle_border: Color32::from_rgb(180, 194, 205),
            surface_teal: Color32::from_rgb(247, 251, 251),
            surface_teal_border: Color32::from_rgb(208, 232, 228),
            surface_blue: Color32::from_rgb(247, 249, 253),
            surface_blue_border: Color32::from_rgb(212, 224, 240),
            navy: Color32::from_rgb(15, 37, 55),
            header_sub: Color32::from_rgb(188, 207, 220),
            header_chip_bg: Color32::from_rgb(27, 59, 78),
            header_chip_fg: Color32::from_rgb(215, 238, 232),
            header_dot: Color32::from_rgb(80, 220, 170),
            logo_dot: Color32::from_rgb(255, 205, 100),
            accent: Color32::from_rgb(13, 148, 136),
            accent_dark: Color32::from_rgb(9, 113, 105),
            accent_soft: Color32::from_rgb(226, 246, 242),
            accent_border: Color32::from_rgb(154, 214, 204),
            accent_hover: Color32::from_rgb(207, 239, 233),
            green: Color32::from_rgb(16, 140, 100),
            green_soft: Color32::from_rgb(228, 247, 239),
            green_border: Color32::from_rgb(160, 218, 196),
            amber: Color32::from_rgb(176, 108, 8),
            amber_soft: Color32::from_rgb(254, 245, 224),
            amber_border: Color32::from_rgb(240, 210, 160),
            red: Color32::from_rgb(194, 60, 60),
            red_soft: Color32::from_rgb(253, 236, 236),
            red_border: Color32::from_rgb(235, 178, 178),
            blue: Color32::from_rgb(45, 105, 190),
            blue_soft: Color32::from_rgb(234, 241, 252),
            blue_border: Color32::from_rgb(176, 200, 235),
            purple: Color32::from_rgb(125, 76, 180),
            shadow_card: Color32::from_rgba_unmultiplied(15, 35, 55, 16),
            shadow_dialog: Color32::from_rgba_unmultiplied(10, 25, 40, 70),
            grid: Color32::from_rgb(235, 241, 245),
            plot_bg: Color32::from_rgb(249, 252, 253),
            axis: Color32::from_rgb(170, 186, 198),
            row_alt: Color32::from_rgb(240, 248, 247),
            track: Color32::from_rgb(232, 240, 244),
            bar_empty: Color32::from_rgb(196, 210, 218),
            bar_soft: Color32::from_rgb(120, 190, 182),
            bar_faint: Color32::from_rgb(200, 214, 222),
            bar_ramp: [
                Color32::from_rgb(13, 148, 136),
                Color32::from_rgb(45, 163, 152),
                Color32::from_rgb(83, 180, 170),
                Color32::from_rgb(122, 196, 188),
                Color32::from_rgb(158, 212, 205),
                Color32::from_rgb(190, 226, 221),
            ],
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(14, 21, 29),
            card: Color32::from_rgb(23, 33, 44),
            on_accent: Color32::from_rgb(255, 255, 255),
            text: Color32::from_rgb(228, 237, 244),
            muted: Color32::from_rgb(146, 164, 180),
            border: Color32::from_rgb(46, 60, 74),
            faint: Color32::from_rgb(19, 28, 37),
            subtle: Color32::from_rgb(34, 46, 58),
            subtle_hover: Color32::from_rgb(46, 60, 74),
            subtle_border: Color32::from_rgb(74, 92, 108),
            surface_teal: Color32::from_rgb(20, 38, 41),
            surface_teal_border: Color32::from_rgb(38, 72, 70),
            surface_blue: Color32::from_rgb(22, 34, 50),
            surface_blue_border: Color32::from_rgb(44, 64, 92),
            navy: Color32::from_rgb(9, 15, 21),
            header_sub: Color32::from_rgb(152, 174, 192),
            header_chip_bg: Color32::from_rgb(28, 44, 58),
            header_chip_fg: Color32::from_rgb(196, 228, 222),
            header_dot: Color32::from_rgb(80, 220, 170),
            logo_dot: Color32::from_rgb(255, 205, 100),
            accent: Color32::from_rgb(45, 190, 175),
            accent_dark: Color32::from_rgb(30, 158, 146),
            accent_soft: Color32::from_rgb(21, 56, 58),
            accent_border: Color32::from_rgb(40, 100, 96),
            accent_hover: Color32::from_rgb(28, 72, 73),
            green: Color32::from_rgb(84, 206, 156),
            green_soft: Color32::from_rgb(21, 52, 43),
            green_border: Color32::from_rgb(42, 108, 84),
            amber: Color32::from_rgb(236, 184, 82),
            amber_soft: Color32::from_rgb(56, 45, 22),
            amber_border: Color32::from_rgb(112, 88, 38),
            red: Color32::from_rgb(242, 132, 124),
            red_soft: Color32::from_rgb(60, 31, 31),
            red_border: Color32::from_rgb(120, 58, 58),
            blue: Color32::from_rgb(118, 174, 244),
            blue_soft: Color32::from_rgb(25, 42, 68),
            blue_border: Color32::from_rgb(48, 78, 124),
            purple: Color32::from_rgb(176, 138, 236),
            shadow_card: Color32::from_rgba_unmultiplied(0, 0, 0, 70),
            shadow_dialog: Color32::from_rgba_unmultiplied(0, 0, 0, 130),
            grid: Color32::from_rgb(36, 48, 60),
            plot_bg: Color32::from_rgb(19, 28, 37),
            axis: Color32::from_rgb(92, 108, 122),
            row_alt: Color32::from_rgb(24, 38, 42),
            track: Color32::from_rgb(34, 46, 58),
            bar_empty: Color32::from_rgb(72, 88, 102),
            bar_soft: Color32::from_rgb(58, 132, 126),
            bar_faint: Color32::from_rgb(66, 82, 96),
            bar_ramp: [
                Color32::from_rgb(45, 190, 175),
                Color32::from_rgb(56, 178, 166),
                Color32::from_rgb(68, 166, 156),
                Color32::from_rgb(80, 154, 146),
                Color32::from_rgb(92, 142, 136),
                Color32::from_rgb(104, 130, 126),
            ],
        }
    }

    /// Accent colour with an explicit alpha (chart fills and hover bands).
    pub fn accent_rgba(&self, alpha: u8) -> Color32 {
        let c = self.accent;
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
    }

    /// Status green with an explicit alpha (tolerance bands, matched bars).
    pub fn green_rgba(&self, alpha: u8) -> Color32 {
        let c = self.green;
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
    }
}

thread_local! {
    static CURRENT: std::cell::Cell<Palette> = std::cell::Cell::new(Palette::light());
}

/// The palette currently in use.
pub fn pal() -> Palette {
    CURRENT.with(|cell| cell.get())
}

pub fn set_dark(dark: bool) {
    CURRENT.with(|cell| cell.set(if dark { Palette::dark() } else { Palette::light() }));
}

pub fn is_dark() -> bool {
    pal().dark
}
