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
                0xffffff, 0xf4f5f7, 0xe9ebef, 0x272b33, 0x606671, 0xd7dae0, 0x365eb2, 0xdfdfe0,
            ],
            (Self::Zed, true) => [
                0x282c33, 0x23262d, 0x1b1e24, 0xe0e4eb, 0xa8afbc, 0x393e49, 0x83b6f3, 0x454a56,
            ],
            (Self::Fresh, false) => [
                0xfcfdfe, 0xf5f7f9, 0xe8edf1, 0x243140, 0x5b6b7b, 0xd7dfe6, 0x4d7096, 0xe1e9f1,
            ],
            (Self::Fresh, true) => [
                0x222c35, 0x1c252e, 0x151b21, 0xe7edf2, 0xafbdca, 0x37424e, 0xacc9e3, 0x304052,
            ],
            (Self::Ink, false) => [
                0xfdfbf7, 0xf6f3ed, 0xe9e5db, 0x302b24, 0x776c60, 0xded7ca, 0x935d3b, 0xefe4d4,
            ],
            (Self::Ink, true) => [
                0x29241f, 0x211e1a, 0x181612, 0xeee8df, 0xbcb0a1, 0x413930, 0xdfac7f, 0x41352c,
            ],
        };
        let chrome = match (self, dark) {
            (Self::Zed, true) => 0x22252b,
            (Self::Zed, false) => 0xf0f1f4,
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
