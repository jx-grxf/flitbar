//! Everyday units, typed as `10 km in miles`.

use crate::calc;

/// Names in English and German, how much of the base unit one is, and the short name for the result.
type Unit = (&'static [&'static str], f64, &'static str);

const LENGTH: &[Unit] = &[
    (&["mm", "millimeter", "millimetre"], 0.001, "mm"),
    (&["cm", "centimeter", "centimetre", "zentimeter"], 0.01, "cm"),
    (&["m", "meter", "metre", "meters", "metres"], 1.0, "m"),
    (&["km", "kilometer", "kilometre", "kilometers"], 1000.0, "km"),
    (&["in", "inch", "inches", "zoll", "\""], 0.0254, "in"),
    (&["ft", "foot", "feet", "fuß", "fuss"], 0.3048, "ft"),
    (&["yd", "yard", "yards"], 0.9144, "yd"),
    (&["mi", "mile", "miles", "meile", "meilen"], 1609.344, "mi"),
];
const WEIGHT: &[Unit] = &[
    (&["mg", "milligramm"], 0.000_001, "mg"),
    (&["g", "gram", "grams", "gramm"], 0.001, "g"),
    (&["kg", "kilo", "kilogram", "kilogramm"], 1.0, "kg"),
    (&["t", "ton", "tonne", "tonnen"], 1000.0, "t"),
    (&["oz", "ounce", "ounces", "unze", "unzen"], 0.028_349_523_125, "oz"),
    (&["lb", "lbs", "pound", "pounds", "pfund"], 0.453_592_37, "lb"),
];
const VOLUME: &[Unit] = &[
    (&["ml", "milliliter"], 0.001, "ml"),
    (&["cl", "centiliter", "zentiliter"], 0.01, "cl"),
    (&["l", "liter", "litre", "liters", "litres"], 1.0, "l"),
    (&["cup", "cups"], 0.236_588_236_5, "cup"),
    (&["pt", "pint", "pints"], 0.473_176_473, "pt"),
    (&["gal", "gallon", "gallons", "gallone", "gallonen"], 3.785_411_784, "gal"),
];
const SPEED: &[Unit] = &[
    (&["km/h", "kmh", "kph"], 1.0 / 3.6, "km/h"),
    (&["m/s", "ms"], 1.0, "m/s"),
    (&["mph"], 0.44704, "mph"),
    (&["kn", "knots", "knoten"], 1852.0 / 3600.0, "kn"),
];
const TIME: &[Unit] = &[
    (&["s", "sec", "second", "seconds", "sekunde", "sekunden"], 1.0, "s"),
    (&["min", "minute", "minutes", "minuten"], 60.0, "min"),
    (&["h", "hour", "hours", "stunde", "stunden"], 3600.0, "h"),
    (&["d", "day", "days", "tag", "tage"], 86_400.0, "d"),
    (&["week", "weeks", "woche", "wochen"], 604_800.0, "weeks"),
];
const DATA: &[Unit] = &[
    (&["byte", "bytes"], 1.0, "bytes"),
    (&["kb"], 1e3, "KB"),
    (&["mb"], 1e6, "MB"),
    (&["gb"], 1e9, "GB"),
    (&["tb"], 1e12, "TB"),
    (&["kib"], 1024.0, "KiB"),
    (&["mib"], 1_048_576.0, "MiB"),
    (&["gib"], 1_073_741_824.0, "GiB"),
    (&["tib"], 1_099_511_627_776.0, "TiB"),
];
const KINDS: [&[Unit]; 6] = [LENGTH, WEIGHT, VOLUME, SPEED, TIME, DATA];

/// The results as text. Without a target it lists the other units, but only if `alone` allows that,
/// because `5 min` may be the start of a name.
pub fn convert(query: &str, alone: bool) -> Vec<String> {
    let query = query.trim().to_lowercase();
    let end = query.find(|c: char| !c.is_ascii_digit() && !"-.,".contains(c)).unwrap_or(query.len());
    let Ok(value) = query[..end].replace(',', ".").parse::<f64>() else { return Vec::new() };
    let mut words = query[end..].split_whitespace();
    let Some(from) = words.next() else { return Vec::new() };
    let to = match (words.next(), words.next(), words.next()) {
        (Some("in" | "to" | "nach" | "zu" | "as" | "="), Some(to), None) => Some(to),
        (None, ..) if alone => None,
        _ => return Vec::new(),
    };
    if let Some(from) = degrees(from) {
        let celsius = match from {
            'C' => value,
            'F' => (value - 32.0) / 1.8,
            _ => value - 273.15,
        };
        let wanted = to.map(degrees);
        let scales = [('C', celsius, "°C"), ('F', celsius * 1.8 + 32.0, "°F"), ('K', celsius + 273.15, "K")];
        let fits = |scale: char| wanted.map_or(scale != from, |wanted| wanted == Some(scale));
        return scales.iter().filter(|scale| fits(scale.0)).map(|(_, value, name)| written(*value, name)).collect();
    }
    let find = |kind: &'static [Unit], name: &str| kind.iter().find(|unit| unit.0.contains(&name));
    for kind in KINDS {
        let Some(from) = find(kind, from) else { continue };
        let base = value * from.1;
        return match to {
            Some(to) => find(kind, to).map(|to| written(base / to.1, to.2)).into_iter().collect(),
            None => kind.iter().filter(|unit| unit.2 != from.2).map(|to| written(base / to.1, to.2)).collect(),
        };
    }
    Vec::new()
}

fn degrees(name: &str) -> Option<char> {
    match name.trim_start_matches('°') {
        "c" | "celsius" => Some('C'),
        "f" | "fahrenheit" => Some('F'),
        "k" | "kelvin" => Some('K'),
        _ => None,
    }
}

/// Six digits that count are enough for everyday use, and whole numbers stay whole.
fn written(value: f64, unit: &str) -> String {
    let digits = if value == 0.0 { 0 } else { (5 - value.abs().log10().floor() as i32).clamp(0, 12) };
    let factor = 10f64.powi(digits);
    format!("{} {unit}", calc::format((value * factor).round() / factor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_with_a_target() {
        let one = |query| convert(query, false).first().cloned().unwrap_or_default();
        assert_eq!(one("10 km in miles"), "6.21371 mi");
        assert_eq!(one("10km to m"), "10000 m");
        assert_eq!(one("2,5 kg nach pfund"), "5.51156 lb");
        assert_eq!(one("5 in in cm"), "12.7 cm");
        assert_eq!(one("100 °F in °C"), "37.7778 °C");
        assert_eq!(one("0 c in k"), "273.15 K");
        assert_eq!(one("1 GiB in MiB"), "1024 MiB");
        assert_eq!(one("90 min in h"), "1.5 h");
        assert_eq!(one("1234567 m in m"), "1234567 m");
    }

    #[test]
    fn leaves_everything_else_alone() {
        for query in ["", "10", "km in miles", "10 km in kg", "10 km in", "10 files in miles", "7 zip", "1.2.3 km in m"]
        {
            assert_eq!(convert(query, false), Vec::<String>::new(), "{query}");
        }
        assert_eq!(convert("5 min", false), Vec::<String>::new());
        assert_eq!(convert("20 c", true), ["68 °F", "293.15 K"]);
        assert_eq!(convert("1 l", true).len(), VOLUME.len() - 1);
    }
}
