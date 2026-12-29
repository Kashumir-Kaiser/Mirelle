//! UI colors in sRGB, independent of the native COLORREF byte order.
//! Contrast themes use system colors without alteration.
#![forbid(unsafe_code)]

#[derive(Clone, Copy)]
pub struct Palette {
    pub paper: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub alert: u32,
    pub border: u32,
    pub inactive: u32,
    pub action: u32,
    pub action_down: u32,
    pub action_text: u32,
}

pub const LIGHT: Palette = Palette {
    paper: 0xfff9ec,
    text: 0x182944,
    muted: 0x4a596b,
    accent: 0x136253,
    alert: 0x99302f,
    border: 0x807968,
    inactive: 0xede8dd,
    action: 0x20385b,
    action_down: 0x0d1d32,
    action_text: 0xffffff,
};
pub const DARK: Palette = Palette {
    paper: 0x1b2230,
    text: 0xfffaec,
    muted: 0xc4cfdf,
    accent: 0x9edcce,
    alert: 0xffb2a5,
    border: 0x8b98a9,
    inactive: 0x334055,
    action: 0xaeddd4,
    action_down: 0x8cc1b7,
    action_text: 0x162836,
};

fn luminance(c: u32) -> f64 {
    let channel = |value: u32| {
        let n = f64::from(value & 255) / 255.;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c >> 16) + 0.7152 * channel(c >> 8) + 0.0722 * channel(c)
}

pub fn ratio(a: u32, b: u32) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Palette {
    // Some Windows accent combinations have white text on a pale highlight.
    // Respect legible system pairs, fall back to the tested action colors.
    pub fn selection(self, background: u32, text: u32) -> (u32, u32) {
        if ratio(text, background) >= 4.5 && ratio(background, self.paper) >= 3. {
            (background, text)
        } else {
            (self.action, self.action_text)
        }
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
