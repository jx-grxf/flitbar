//! Colours as people write them on websites.

/// Reads `#f80`, `#ff8800` and `rgb(255, 136, 0)` as `0xRRGGBB`.
pub fn parse(text: &str) -> Option<u32> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(digits) = text.strip_prefix('#') {
        let value = u32::from_str_radix(digits, 16).ok().filter(|_| !digits.starts_with('+'))?;
        return match digits.len() {
            3 => Some([8, 4, 0].iter().fold(0, |sum, shift| sum * 256 + (value >> shift & 0xF) * 0x11)),
            6 => Some(value),
            _ => None,
        };
    }
    let inside = text.strip_prefix("rgb(")?.strip_suffix(')')?;
    let parts: Vec<u8> = inside.split(',').map(|part| part.trim().parse()).collect::<Result<_, _>>().ok()?;
    let [red, green, blue] = parts.try_into().ok()?;
    Some(u32::from_be_bytes([0, red, green, blue]))
}

/// The colour in all three ways.
pub fn forms(rgb: u32) -> [(&'static str, String); 3] {
    let [_, red, green, blue] = rgb.to_be_bytes();
    let (hue, saturation, light) = hsl(red, green, blue);
    [
        ("Hex", format!("#{rgb:06X}")),
        ("RGB", format!("rgb({red}, {green}, {blue})")),
        ("HSL", format!("hsl({hue}, {saturation}%, {light}%)")),
    ]
}

/// In degrees and percent.
fn hsl(red: u8, green: u8, blue: u8) -> (u32, u32, u32) {
    let [r, g, b] = [red, green, blue].map(|part| f64::from(part) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (light, range) = ((most + least) / 2.0, most - least);
    let percent = |value: f64| (value * 100.0).round() as u32;
    if range == 0.0 {
        return (0, 0, percent(light));
    }
    let sector = match most {
        most if most == r => ((g - b) / range).rem_euclid(6.0),
        most if most == g => (b - r) / range + 2.0,
        _ => (r - g) / range + 4.0,
    };
    ((sector * 60.0).round() as u32 % 360, percent(range / (1.0 - (2.0 * light - 1.0).abs())), percent(light))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_in_every_form() {
        for text in ["#ff8800", "#F80", " rgb(255,136, 0) "] {
            assert_eq!(parse(text), Some(0xFF8800), "{text}");
        }
        for text in ["", "#", "#ff88", "ff8800", "#+f80ab", "rgb(256,0,0)", "rgb(1,2)", "#include"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn all_forms_mean_the_same() {
        assert_eq!(forms(0xFF8800).map(|(_, form)| form), ["#FF8800", "rgb(255, 136, 0)", "hsl(32, 100%, 50%)"]);
        assert_eq!(forms(0x336699)[2].1, "hsl(210, 50%, 40%)");
        assert_eq!(forms(0xFFFFFF)[2].1, "hsl(0, 0%, 100%)");
        assert_eq!(forms(0)[0].1, "#000000");
    }
}
