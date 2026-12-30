use super::Palette;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ThemeColors {
    #[serde(serialize_with = "serialize_hex")]
    pub surface: u32,
    #[serde(serialize_with = "serialize_hex")]
    pub accent: u32,
}

fn serialize_hex<S: Serializer>(value: &u32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&format!("#{value:06X}"))
}

impl ThemeColors {
    pub fn parse_hex(text: &str) -> Option<u32> {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct CustomTheme {
    pub light: ThemeColors,
    pub dark: ThemeColors,
}

impl Default for CustomTheme {
    fn default() -> Self {
        Self {
            light: ThemeColors {
                surface: 0xf7faf9,
                accent: 0x2f6258,
            },
            dark: ThemeColors {
                surface: 0x202a2a,
                accent: 0x8ccabd,
            },
        }
    }
}

impl CustomTheme {
    pub fn variant(&self, dark: bool) -> ThemeColors {
        if dark { self.dark } else { self.light }
    }

    pub fn variant_mut(&mut self, dark: bool) -> &mut ThemeColors {
        if dark {
            &mut self.dark
        } else {
            &mut self.light
        }
    }
}

// Recover individual malformed colors without discarding other user preferences.
impl<'de> Deserialize<'de> for CustomTheme {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let mut theme = Self::default();
        for (name, colors) in [("light", &mut theme.light), ("dark", &mut theme.dark)] {
            for (key, destination) in [
                ("surface", &mut colors.surface),
                ("accent", &mut colors.accent),
            ] {
                if let Some(color) = value[name][key].as_str().and_then(ThemeColors::parse_hex) {
                    *destination = color;
                }
            }
        }
        Ok(theme)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ResolvedPalette {
    pub paper: u32,
    pub panel: u32,
    pub canvas: u32,
    pub ink: u32,
    pub muted: u32,
    pub line: u32,
    pub accent: u32,
    pub chrome: u32,
    pub selected: u32,
    pub on_accent: u32,
}

impl Palette {
    pub(crate) fn resolve(self, custom: &CustomTheme, dark: bool) -> ResolvedPalette {
        let [paper, panel, canvas, ink, muted, line, accent, selected] = match (self, dark) {
            (Self::Custom, _) => return custom.variant(dark).resolve(),
            (Self::Zed, false) => [
                0xffffff, 0xf4f6f9, 0xe8ecf2, 0x202838, 0x546074, 0xd2d9e4, 0x2f58b5, 0xdce8fc,
            ],
            (Self::Zed, true) => [
                0x282d36, 0x222730, 0x181c23, 0xe9eef6, 0xb1bdce, 0x414a59, 0x8db9ff, 0x333f56,
            ],
            (Self::Fresh, false) => [
                0xfcfdff, 0xf2f7fa, 0xe3ecf1, 0x203343, 0x506479, 0xcddce5, 0x37618b, 0xd9e8f4,
            ],
            (Self::Fresh, true) => [
                0x242e38, 0x1c262e, 0x141c24, 0xe5eef6, 0xb2c2d1, 0x3b4a58, 0x9ecbf4, 0x314353,
            ],
            (Self::Ink, false) => [
                0xfefcf8, 0xf8f4ed, 0xebe5da, 0x342a23, 0x685c50, 0xded5c8, 0x8a502c, 0xf2e3d1,
            ],
            (Self::Ink, true) => [
                0x2a251f, 0x231f1b, 0x1a1714, 0xf3ebe1, 0xc7b8a6, 0x4a4037, 0xebbb8b, 0x45372c,
            ],
        };
        let chrome = match (self, dark) {
            (Self::Zed, true) => 0x232831,
            (Self::Zed, false) => 0xf8f9fc,
            _ => panel,
        };
        ResolvedPalette {
            paper,
            panel,
            canvas,
            ink,
            muted,
            line,
            accent,
            chrome,
            selected,
            on_accent: contrasting_ink(luminance(accent)),
        }
    }
}

const BLACK: u32 = 0;
const WHITE: u32 = 0xffffff;
const TEXT_CONTRAST: f32 = 4.5;
const SELECTION_CONTRAST: f32 = 1.25;

fn mix(color: u32, toward: u32, amount: u32) -> u32 {
    let channel = |shift: u32| {
        let a = (color >> shift) & 255;
        let b = (toward >> shift) & 255;
        (a * (255 - amount) + b * amount + 127) / 255
    };
    channel(16) << 16 | channel(8) << 8 | channel(0)
}

// Use the nearest 8-bit blend along a tint or shade that meets the threshold.
fn mix_until(color: u32, toward: u32, acceptable: impl Fn(u32) -> bool) -> u32 {
    if acceptable(color) {
        return color;
    }
    let mut lo = 0;
    let mut hi = 255;
    while hi - lo > 1 {
        let mid = (hi + lo) / 2;
        if acceptable(mix(color, toward, mid)) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(color, toward, hi)
}

fn luminance(rgb: u32) -> f32 {
    let linear = |shift: u32| {
        let channel = ((rgb >> shift) & 255) as f32 / 255.;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}

fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
pub(crate) fn has_text_contrast(text: u32, background: u32) -> bool {
    contrast(luminance(text), luminance(background)) >= TEXT_CONTRAST
}

fn contrasting_ink(background: f32) -> u32 {
    if contrast(background, 0.) >= contrast(background, 1.) {
        BLACK
    } else {
        WHITE
    }
}

impl ThemeColors {
    fn resolve(self) -> ResolvedPalette {
        let paper = self.surface;
        let lightness = luminance(paper);
        let foreground = contrasting_ink(lightness);
        // Near black, lift the secondary surfaces. For midtones with dark text,
        // lift instead of shading to retain enough headroom for readable labels.
        let shade = if lightness < 0.03 || (foreground == BLACK && lightness < 0.35) {
            WHITE
        } else {
            BLACK
        };
        let panel = mix(paper, shade, 12);
        let chrome = mix(paper, shade, 18);
        let canvas = mix(paper, shade, 26);
        let tinted = mix(panel, self.accent, 32);
        let panel_lightness = luminance(panel);
        let distinct = |color| contrast(luminance(color), panel_lightness) >= SELECTION_CONTRAST;
        let selected = if distinct(tinted)
            && contrast(luminance(tinted), luminance(foreground)) >= TEXT_CONTRAST
        {
            tinted
        } else {
            mix_until(panel, shade, distinct)
        };
        let levels = [paper, panel, chrome, canvas, selected].map(luminance);
        let min = levels.into_iter().fold(1., f32::min);
        let max = levels.into_iter().fold(0., f32::max);
        let low = (min + 0.05) / TEXT_CONTRAST - 0.05;
        let high = (max + 0.05) * TEXT_CONTRAST - 0.05;
        let readable = |color| {
            mix_until(color, foreground, |candidate| {
                let level = luminance(candidate);
                level <= low || level >= high
            })
        };
        let accent = readable(self.accent);
        ResolvedPalette {
            paper,
            panel,
            chrome,
            canvas,
            selected,
            accent,
            ink: readable(mix(paper, foreground, 220)),
            muted: readable(mix(paper, foreground, 152)),
            line: mix(panel, foreground, 40),
            on_accent: contrasting_ink(luminance(accent)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    // Settings, the queue and the template picker all draw labels and focus
    // rings directly on these surfaces, including the selected row.
    #[test]
    fn built_in_labels_and_focus_rings_stay_readable_on_every_surface() {
        for palette in [Palette::Zed, Palette::Fresh, Palette::Ink, Palette::Custom] {
            for dark in [false, true] {
                let p = palette.resolve(&CustomTheme::default(), dark);
                for bg in [p.paper, p.panel, p.chrome, p.canvas, p.selected] {
                    for fg in [p.ink, p.muted, p.accent] {
                        assert!(
                            has_text_contrast(fg, bg),
                            "{palette:?}, dark={dark}: #{fg:06x} on #{bg:06x}"
                        );
                    }
                }
                assert!(has_text_contrast(p.on_accent, p.accent));
            }
        }
    }

    #[test]
    fn preferences_recover_missing_or_damaged_colors_individually() {
        let legacy: Preferences = serde_json::from_str(r#"{"palette":"ink"}"#).unwrap();
        assert_eq!(legacy.palette, Palette::Ink);
        assert_eq!(legacy.custom_theme, CustomTheme::default());
        let mut prefs: Preferences = serde_json::from_str(
            r##"{
            "palette":"custom","default_zoom":125,
            "custom_theme":{"light":{"surface":"#e0FEFF","accent":"#123X56"},"dark":null}
        }"##,
        )
        .unwrap();
        assert_eq!(prefs.palette, Palette::Custom);
        assert_eq!(prefs.default_zoom, 125);
        assert_eq!(prefs.custom_theme.light.surface, 0xe0feff);
        assert_eq!(
            prefs.custom_theme.light.accent,
            CustomTheme::default().light.accent
        );
        assert_eq!(prefs.custom_theme.dark, CustomTheme::default().dark);
        prefs.custom_theme.variant_mut(true).accent = 0x123456;
        let json = serde_json::to_value(&prefs).unwrap();
        assert_eq!(json["custom_theme"]["dark"]["accent"], "#123456");
        assert_eq!(
            serde_json::from_value::<Preferences>(json)
                .unwrap()
                .custom_theme,
            prefs.custom_theme
        );
        for invalid in ["", "123", "＃AABBCC", "+00123", "00 000", "#FFFFFF00"] {
            assert!(ThemeColors::parse_hex(invalid).is_none(), "{invalid}");
        }
        assert_eq!(ThemeColors::parse_hex("  00aBcD  "), Some(0x00abcd));
    }

    #[test]
    fn custom_text_is_readable_on_all_surfaces_and_preserves_usable_accents() {
        for surface in [
            BLACK, WHITE, 0x757575, 0x767676, 0x787878, 0xffff00, 0x0000ff, 0xff0000, 0xbbeef2,
        ] {
            for requested in [BLACK, WHITE, surface, 0xff00ff, 0xaabb11] {
                let c = ThemeColors {
                    surface,
                    accent: requested,
                }
                .resolve();
                assert_eq!(c.paper, surface);
                assert!(contrast(luminance(c.selected), luminance(c.panel)) >= SELECTION_CONTRAST);
                for background in [c.paper, c.panel, c.canvas, c.chrome, c.selected] {
                    for fg in [c.ink, c.muted, c.accent] {
                        assert!(
                            contrast(luminance(background), luminance(fg)) >= TEXT_CONTRAST,
                            "surface #{surface:06x}, text #{fg:06x}, background #{background:06x}"
                        );
                    }
                }
                assert!(contrast(luminance(c.on_accent), luminance(c.accent)) >= TEXT_CONTRAST);
            }
        }
        let theme = CustomTheme::default();
        for dark in [true, false] {
            assert_eq!(
                Palette::Custom.resolve(&theme, dark).accent,
                theme.variant(dark).accent
            );
        }
    }
}
