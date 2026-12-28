// SPDX-License-Identifier: AGPL-3.0-or-later
//! Turns one unit into others. The search of the shell asks here too: "5 miles in km".
use super::*;

const KIND: u16 = 1;
const FROM: u16 = 2;
const PAD: u16 = 3;
const VALUE: u16 = 1;

/// A unit: how it is written, its name, what else people type for it, and how many of the first one it is.
type Unit = (&'static str, &'static str, &'static [&'static str], f64);
type Kind = (&'static str, &'static [Unit]);

#[rustfmt::skip]
const KINDS: &[Kind] = &[
    ("Length", &[
        ("m", "Metres", &["metre", "metres", "meter", "meters"], 1.0),
        ("km", "Kilometres", &["kilometre", "kilometres", "kilometer", "kilometers"], 1000.0),
        ("cm", "Centimetres", &["centimetre", "centimetres", "centimeter", "centimeters"], 0.01),
        ("mm", "Millimetres", &["millimetre", "millimetres", "millimeter", "millimeters"], 0.001),
        ("mi", "Miles", &["mile", "miles"], 1609.344),
        ("yd", "Yards", &["yard", "yards"], 0.9144),
        ("ft", "Feet", &["foot", "feet", "'"], 0.3048),
        ("in", "Inches", &["inch", "inches", "\""], 0.0254),
        ("nmi", "Nautical miles", &[], 1852.0),
    ]),
    ("Weight", &[
        ("kg", "Kilograms", &["kilo", "kilos", "kilogram", "kilograms"], 1.0),
        ("g", "Grams", &["gram", "grams"], 0.001),
        ("mg", "Milligrams", &["milligram", "milligrams"], 1e-6),
        ("t", "Tonnes", &["tonne", "tonnes"], 1000.0),
        ("lb", "Pounds", &["lbs", "pound", "pounds"], 0.45359237),
        ("oz", "Ounces", &["ounce", "ounces"], 0.028349523125),
        ("st", "Stones", &["stone", "stones"], 6.35029318),
    ]),
    // The way from one to another isn't only a factor: see `turned`.
    ("Temperature", &[
        ("°C", "Celsius", &["c", "celsius"], 1.0),
        ("°F", "Fahrenheit", &["f", "fahrenheit"], 1.0),
        ("K", "Kelvin", &["kelvin"], 1.0),
    ]),
    ("Volume", &[
        ("L", "Litres", &["litre", "litres", "liter", "liters"], 1.0),
        ("mL", "Millilitres", &["millilitre", "millilitres", "milliliter", "milliliters"], 0.001),
        ("m³", "Cubic metres", &["m3"], 1000.0),
        ("gal", "Gallons, US", &["gallon", "gallons"], 3.785411784),
        ("qt", "Quarts, US", &["quart", "quarts"], 0.946352946),
        ("pt", "Pints, US", &["pint", "pints"], 0.473176473),
        ("cup", "Cups, US", &["cups"], 0.2365882365),
        ("fl oz", "Fluid ounces, US", &["floz"], 0.0295735295625),
        ("tbsp", "Tablespoons, US", &["tablespoon", "tablespoons"], 0.01478676478125),
        ("tsp", "Teaspoons, US", &["teaspoon", "teaspoons"], 0.00492892159375),
    ]),
    ("Area", &[
        ("m²", "Square metres", &["m2", "sqm"], 1.0),
        ("km²", "Square kilometres", &["km2"], 1e6),
        ("ha", "Hectares", &["hectare", "hectares"], 1e4),
        ("ac", "Acres", &["acre", "acres"], 4046.8564224),
        ("ft²", "Square feet", &["ft2", "sqft"], 0.09290304),
        ("in²", "Square inches", &["in2"], 0.00064516),
        ("mi²", "Square miles", &["mi2"], 2589988.110336),
    ]),
    ("Speed", &[
        ("km/h", "Kilometres an hour", &["kmh", "kph"], 1.0),
        ("m/s", "Metres a second", &["mps"], 3.6),
        ("mph", "Miles an hour", &["mi/h"], 1.609344),
        ("kn", "Knots", &["knot", "knots", "kt"], 1.852),
    ]),
    ("Time", &[
        ("s", "Seconds", &["sec", "second", "seconds"], 1.0),
        ("min", "Minutes", &["minute", "minutes"], 60.0),
        ("h", "Hours", &["hour", "hours", "hr"], 3600.0),
        ("d", "Days", &["day", "days"], 86400.0),
        ("wk", "Weeks", &["week", "weeks"], 604800.0),
        ("yr", "Years of 365 days", &["year", "years"], 31536000.0),
    ]),
    ("Data", &[
        ("B", "Bytes", &["byte", "bytes"], 1.0),
        ("kB", "Kilobytes", &["kilobyte", "kilobytes"], 1e3),
        ("MB", "Megabytes", &["megabyte", "megabytes"], 1e6),
        ("GB", "Gigabytes", &["gigabyte", "gigabytes"], 1e9),
        ("TB", "Terabytes", &["terabyte", "terabytes"], 1e12),
        ("KiB", "Kibibytes", &[], 1024.0),
        ("MiB", "Mebibytes", &[], 1048576.0),
        ("GiB", "Gibibytes", &[], 1073741824.0),
        ("Mbit", "Megabits", &["megabit", "megabits"], 125000.0),
    ]),
    ("Energy", &[
        ("kJ", "Kilojoules", &["kilojoule", "kilojoules"], 1.0),
        ("J", "Joules", &["joule", "joules"], 0.001),
        ("kcal", "Kilocalories", &["calorie", "calories"], 4.184),
        ("kWh", "Kilowatt-hours", &[], 3600.0),
    ]),
    ("Pressure", &[
        ("hPa", "Hectopascals", &["mbar"], 1.0),
        ("bar", "Bars", &["bars"], 1000.0),
        ("psi", "Pounds on a square inch", &[], 68.947572931683),
        ("atm", "Atmospheres", &[], 1013.25),
        ("mmHg", "Millimetres of mercury", &[], 1.33322387415),
    ]),
];

fn turned(kind: usize, from: usize, to: usize, v: f64) -> f64 {
    let list = KINDS[kind].1;
    if KINDS[kind].0 == "Temperature" {
        let c = match from {
            0 => v,
            1 => (v - 32.0) / 1.8,
            _ => v - 273.15,
        };
        return match to {
            0 => c,
            1 => c * 1.8 + 32.0,
            _ => c + 273.15,
        };
    }
    v * list[from].3 / list[to].3
}
/// Six digits that count, without zeros at the end.
pub fn number(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v == 0.0 { "0" } else { "–" }.into();
    }
    let size = v.abs().log10().floor();
    if !(-6.0..15.0).contains(&size) {
        return format!("{v:.4e}").replace('-', "−");
    }
    let digits = (5.0 - size).clamp(0.0, 12.0) as usize;
    let mut out = format!("{v:.digits$}");
    if digits > 0 {
        out = out.trim_end_matches('0').trim_end_matches('.').into();
    }
    if out == "-0" {
        "0".into()
    } else {
        out.replace('-', "−")
    }
}
fn unit(word: &str) -> Option<(usize, usize)> {
    let word = word.trim();
    let all = || {
        KINDS
            .iter()
            .enumerate()
            .flat_map(|(k, l)| l.1.iter().enumerate().map(move |(i, u)| ((k, i), u)))
    };
    let low = word.to_lowercase();
    // As it is written, or else in any case: "mb" is what people mean by MB.
    all()
        .find(|(_, u)| u.0 == word)
        .or_else(|| all().find(|(_, u)| u.0.to_lowercase() == low || u.2.contains(&low.as_str())))
        .map(|u| u.0)
}
/// "5 miles in km", "20 c to f", "3 ft = cm".
pub fn asked(q: &str) -> Option<String> {
    let q = q.trim();
    let sign = q.starts_with(['-', '−']) as usize;
    let rest = q.trim_start_matches(['-', '−']);
    let n = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
        .filter(|n| *n > 0)?;
    let v: f64 = rest[..n].replace(',', ".").parse().ok()?;
    let v = if sign == 1 { -v } else { v };
    let words = &rest[n..];
    let (a, b) = [" in ", " to ", " as ", "="]
        .iter()
        .find_map(|w| words.rsplit_once(w))?;
    let ((k, from), (other, to)) = (unit(a)?, unit(b)?);
    (k == other).then(|| format!("{} {}", number(turned(k, from, to, v)), KINDS[k].1[to].0))
}

pub struct Converter {
    kind: usize,
    from: usize,
    value: String,
}
impl Default for Converter {
    fn default() -> Self {
        Converter {
            kind: 0,
            from: 0,
            value: "1".into(),
        }
    }
}
impl Converter {
    fn number(&self) -> Option<f64> {
        let t = self.value.trim().replace(',', ".").replace('−', "-");
        t.parse().ok().filter(|v: &f64| v.is_finite())
    }
}
/// Below the number: the pad's own keyboard has no point and no sign.
const KEYS: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "0", "±"];

impl App for Converter {
    fn view(&mut self, cx: &Cx) -> View {
        let list = KINDS[self.kind].1;
        let v = self.number();
        let mut body = vec![
            Item::Chips {
                title: String::new(),
                list: (KINDS.iter().enumerate())
                    .map(|(i, k)| (k.0.into(), i == self.kind, (KIND, i as i64)))
                    .collect(),
            },
            Item::Field {
                id: VALUE,
                hint: "A number".into(),
                text: self.value.clone(),
                secret: false,
                lines: 1,
                digits: false,
            },
        ];
        let pad = Item::Cells {
            cols: 3,
            high: 52.0,
            gap: 8.0,
            list: (KEYS.iter().enumerate())
                .map(|(i, k)| Cell {
                    text: (*k).into(),
                    look: Look::Tonal,
                    msg: Some((PAD, i as i64)),
                    ..Default::default()
                })
                .collect(),
        };
        body.extend(list.iter().enumerate().map(|(i, u)| {
            Item::Row(Row {
                title: u.1.into(),
                sub: u.0.into(),
                on: i == self.from,
                end: End::Text(
                    v.map_or("–".into(), |v| number(turned(self.kind, self.from, i, v))),
                ),
                msg: Some((FROM, i as i64)),
                ..Default::default()
            })
        }));
        let mut out = View {
            title: "Converter".into(),
            actions: vec![("backspace", (PAD, 100))],
            body,
            ..Default::default()
        };
        if cx.wide {
            (out.side, out.side_part) = (vec![Item::Gap(8.0), pad], 40);
        } else {
            out.body.push(Item::Gap(8.0));
            out.body.push(pad);
        }
        out
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            (KIND, k) if (k as usize) < KINDS.len() => {
                (self.kind, self.from) = (k as usize, 0);
                cx.focus(None);
            }
            // What was the result is what one starts from now.
            (FROM, i) if (i as usize) < KINDS[self.kind].1.len() => self.from = i as usize,
            (PAD, 100) => drop(self.value.pop()),
            (PAD, i) => match KEYS.get(i as usize) {
                Some(&"±") => {
                    self.value = match self.value.strip_prefix(['-', '−']) {
                        Some(v) => v.into(),
                        None => format!("−{}", self.value),
                    }
                }
                Some(&".") if self.value.contains(['.', ',']) => {}
                Some(k) if self.value.chars().count() < 16 => self.value.push_str(k),
                _ => {}
            },
            _ => {}
        }
    }
    fn hold(&mut self, m: Msg, _: &mut Cx) -> bool {
        let all = m == (PAD, 100);
        if all {
            self.value.clear();
        }
        all
    }
    fn text(&mut self, _: u16, t: String, _: &mut Cx) {
        self.value = t.chars().take(24).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_ask() {
        for (q, a) in [
            ("5 miles in km", "8.04672 km"),
            ("20c to f", "68 °F"),
            ("-40 f in c", "−40 °C"),
            ("3 ft = cm", "91.44 cm"),
            ("2 in in cm", "5.08 cm"),
            ("1,5 kg in lb", "3.30693 lb"),
            ("1 gb in mb", "1000 MB"),
            ("0 c in k", "273.15 K"),
            ("1 mm in km", "0.000001 km"),
        ] {
            assert_eq!(asked(q).as_deref(), Some(a), "{q}");
        }
        for q in [
            "",
            "5",
            "km in m",
            "5 km in kg",
            "5 x in km",
            "1.2.3 km in m",
            "- in",
            "é in m",
        ] {
            assert_eq!(asked(q), None, "{q}");
        }
    }
    #[test]
    fn there_and_back() {
        for (k, l) in KINDS.iter().enumerate() {
            for a in 0..l.1.len() {
                for b in 0..l.1.len() {
                    let v = turned(k, b, a, turned(k, a, b, 12.5));
                    assert!((v - 12.5).abs() < 1e-9, "{} {a} {b}", l.0);
                }
            }
        }
    }
    #[test]
    fn numbers_stay_short() {
        assert_eq!(number(0.0), "0");
        assert_eq!(number(1234567.0), "1234567");
        assert_eq!(number(-0.5), "−0.5");
        assert_eq!(number(1e20), "1.0000e20");
        assert_eq!(number(f64::NAN), "–");
    }
}
