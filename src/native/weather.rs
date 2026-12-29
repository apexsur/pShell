// SPDX-License-Identifier: AGPL-3.0-or-later
//! The weather in the places someone chose. Open-Meteo answers without a key or an account; all it is told is where
//! a place is, never where the device is. The places are kept in `apps/weather.json`, the last answer in
//! `apps/weather-last.json`, which the widget reads too.
use super::*;
use crate::services::tube::{escape, get};
use crate::tongue::mine;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const DO: u16 = 1;
const PLACE: u16 = 2;
const FOUND: u16 = 3;
const DROP: u16 = 4;
const UNITS: u16 = 5;
const WORDS: u16 = 1;

const ADD: i64 = 0;
const AGAIN: i64 = 1;

/// Seconds after which an answer is old: the service has something new four times an hour.
const OLD: i64 = 30 * 60;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub name: String,
    area: String,
    lat: f64,
    lon: f64,
}
impl Place {
    fn read(v: &Value) -> Option<Place> {
        let word = |k: &str| v[k].as_str().unwrap_or("").to_owned();
        Some(Place {
            name: Some(word("name")).filter(|n| !n.is_empty())?,
            area: word("area"),
            lat: v["lat"].as_f64()?,
            lon: v["lon"].as_f64()?,
        })
    }
    fn saved(&self) -> Value {
        json!({"name": self.name, "area": self.area, "lat": self.lat, "lon": self.lon})
    }
    fn same(&self, o: &Place) -> bool {
        (self.lat - o.lat).abs() < 0.005 && (self.lon - o.lon).abs() < 0.005
    }
}

/// How the sky looks: each has a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sky {
    Sun,
    Moon,
    SunCloud,
    MoonCloud,
    Cloud,
    Fog,
    Rain,
    Snow,
    Storm,
}

/// The numbers of the World Meteorological Organization.
fn sky(code: i64, day: bool) -> (&'static str, Sky) {
    match (code, day) {
        (0, true) => ("Sunny", Sky::Sun),
        (0, _) => ("Clear", Sky::Moon),
        (1, true) => ("Mostly sunny", Sky::SunCloud),
        (1, _) => ("Mostly clear", Sky::MoonCloud),
        (2, true) => ("Partly cloudy", Sky::SunCloud),
        (2, _) => ("Partly cloudy", Sky::MoonCloud),
        (3, _) => ("Cloudy", Sky::Cloud),
        (45 | 48, _) => ("Fog", Sky::Fog),
        (51..=55, _) => ("Drizzle", Sky::Rain),
        (56 | 57 | 66 | 67, _) => ("Freezing rain", Sky::Rain),
        (61 | 63 | 80 | 81, _) => ("Rain", Sky::Rain),
        (65 | 82, _) => ("Heavy rain", Sky::Rain),
        (71 | 73 | 77 | 85, _) => ("Snow", Sky::Snow),
        (75 | 86, _) => ("Heavy snow", Sky::Snow),
        (95..=99, _) => ("Thunderstorm", Sky::Storm),
        _ => ("Unknown", Sky::Cloud),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Hour {
    /// As the place has it: "2026-12-28T14:00".
    at: String,
    warm: f64,
    code: i64,
    rain: i64,
    day: bool,
}
#[derive(Clone, Debug, PartialEq)]
struct Day {
    date: String,
    code: i64,
    high: f64,
    low: f64,
    rain: i64,
    rise: String,
    set: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    at: i64,
    warm: f64,
    feels: f64,
    damp: i64,
    wind: f64,
    code: i64,
    day: bool,
    hours: Vec<Hour>,
    days: Vec<Day>,
}
impl Report {
    /// From an answer of the service. What is missing in a line leaves out only that line.
    fn read(v: &Value, at: i64) -> Option<Report> {
        let now = &v["current"];
        let time = now["time"].as_str()?;
        let (h, d) = (&v["hourly"], &v["daily"]);
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let clock = |v: &Value| {
            v.as_str()
                .and_then(|t| t.split('T').nth(1))
                .map(str::to_owned)
        };
        let days: Vec<Day> = (list(&d["time"]).iter().enumerate())
            .filter_map(|(i, t)| {
                Some(Day {
                    date: t.as_str()?.into(),
                    code: d["weather_code"][i].as_i64()?,
                    high: d["temperature_2m_max"][i].as_f64()?,
                    low: d["temperature_2m_min"][i].as_f64()?,
                    rain: d["precipitation_probability_max"][i].as_i64().unwrap_or(0),
                    rise: clock(&d["sunrise"][i]).unwrap_or_default(),
                    set: clock(&d["sunset"][i]).unwrap_or_default(),
                })
            })
            .collect();
        // Hours that are over don't matter, the one that is now does.
        let from = time.get(..13)?;
        let hours = (list(&h["time"]).iter().enumerate())
            .filter(|(_, t)| t.as_str().and_then(|t| t.get(..13)) >= Some(from))
            .take(24)
            .filter_map(|(i, t)| {
                Some(Hour {
                    at: t.as_str()?.into(),
                    warm: h["temperature_2m"][i].as_f64()?,
                    code: h["weather_code"][i].as_i64()?,
                    rain: h["precipitation_probability"][i].as_i64().unwrap_or(0),
                    day: h["is_day"][i].as_i64() != Some(0),
                })
            })
            .collect();
        Some(Report {
            at,
            warm: now["temperature_2m"].as_f64()?,
            feels: now["apparent_temperature"].as_f64()?,
            damp: now["relative_humidity_2m"].as_i64().unwrap_or(0),
            wind: now["wind_speed_10m"].as_f64().unwrap_or(0.0),
            code: now["weather_code"].as_i64()?,
            day: now["is_day"].as_i64() != Some(0),
            hours,
            days,
        })
    }
}

fn degrees(c: f64, f: bool) -> String {
    let v = if f { c * 1.8 + 32.0 } else { c }.round();
    // No "-0°".
    format!("{}°", v as i64).replace('-', "−")
}
/// "14:00" or "2 PM".
fn hour(at: &str, clock24: bool) -> String {
    let t = at.split('T').next_back().unwrap_or(at);
    let h: u32 = t.get(..2).and_then(|h| h.parse().ok()).unwrap_or(0);
    if clock24 {
        return t.into();
    }
    let half = if h < 12 { "AM" } else { "PM" };
    let twelve = if h % 12 == 0 { 12 } else { h % 12 };
    match t.get(3..5) {
        Some(m) if m != "00" => format!("{twelve}:{m} {half}"),
        _ => format!("{twelve} {half}"),
    }
}
fn weekday(date: &str) -> String {
    date.parse::<chrono::NaiveDate>()
        .map_or_else(|_| date.into(), |d| d.format("%A").to_string())
}

/// The picture of a sky. The same few are asked for again and again.
pub fn picture(of: Sky, px: i32) -> Pic {
    static MADE: Mutex<Vec<(Sky, i32, Pic)>> = Mutex::new(vec![]);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = made.iter().find(|m| (m.0, m.1) == (of, px)) {
        return m.2.clone();
    }
    const SUN: &str = r##"<g fill="none" stroke="#ffb02e" stroke-width="3.2" stroke-linecap="round"><path d="M24 5v4M24 39v4M5 24h4M39 24h4M10.6 10.6l2.8 2.8M34.6 34.6l2.8 2.8M10.6 37.4l2.8-2.8M34.6 13.4l2.8-2.8"/></g><circle cx="24" cy="24" r="9.5" fill="#ffb02e"/>"##;
    const MOON: &str = r##"<path fill="#c3cede" d="M29 7a17.500 17.500 0 1 0 12.500 23.500A14.500 14.500 0 0 1 29 7Z"/>"##;
    let cloud = |x: f32, y: f32, z: f32, c: &str| {
        format!(
            r##"<path transform="translate({x} {y}) scale({z})" fill="{c}" d="M13 36a9 9 0 0 1-1.200-17.900A12.500 12.500 0 0 1 35.800 17 9.600 9.600 0 0 1 35 36Z"/>"##
        )
    };
    let drops = |c: &str, list: &str| {
        format!(
            r##"<path fill="none" stroke="{c}" stroke-width="3.200" stroke-linecap="round" d="{list}"/>"##
        )
    };
    let small = |s: &str| format!(r##"<g transform="translate(15 -1) scale(.66)">{s}</g>"##);
    let (light, dark) = ("#a9bacb", "#7f93a8");
    let art = match of {
        Sky::Sun => SUN.into(),
        Sky::Moon => MOON.into(),
        Sky::SunCloud => small(SUN) + &cloud(-1.0, 8.0, 0.92, light),
        Sky::MoonCloud => small(MOON) + &cloud(-1.0, 8.0, 0.92, light),
        Sky::Cloud => cloud(9.0, 1.0, 0.8, dark) + &cloud(-1.0, 7.0, 0.95, light),
        Sky::Fog => cloud(0.0, -4.0, 1.0, light) + &drops(light, "M10 37h28M15 43h18"),
        Sky::Rain => {
            cloud(0.0, -5.0, 1.0, light) + &drops("#3f93f5", "M15 36l-3 7M25 36l-3 7M35 36l-3 7")
        }
        Sky::Snow => {
            cloud(0.0, -5.0, 1.0, light)
                + &drops("#7cc4ff", "M14 37v.1M24 37v.1M34 37v.1M19 43v.1M29 43v.1")
        }
        Sky::Storm => {
            cloud(0.0, -5.0, 1.0, dark)
                + r##"<path fill="#ffb02e" d="M26 28l-9 11h6l-2 8 10-12h-6.500Z"/>"##
        }
    };
    let text =
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48">{art}</svg>"##);
    let s = crate::draw::icons::svg(text.as_bytes(), px).unwrap_or_else(|| Surface::new(px, px));
    let p = Pic(Arc::new(s));
    if made.len() >= 24 {
        made.remove(0);
    }
    made.push((of, px, p.clone()));
    p
}

fn seconds() -> i64 {
    chrono::Utc::now().timestamp()
}
/// Pictures for the handbook are the same every time, and tests ask nobody.
fn still() -> bool {
    cfg!(test) || std::env::var_os("PSHELL_STILL").is_some()
}

fn ask(p: &Place) -> Result<Value, String> {
    // About a kilometre is near enough.
    get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,apparent_temperature,relative_humidity_2m,is_day,weather_code,wind_speed_10m&hourly=temperature_2m,weather_code,precipitation_probability,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,precipitation_probability_max&timezone=auto&forecast_days=7",
        p.lat, p.lon
    ))
}
fn search(words: &str) -> Result<Vec<Place>, String> {
    let v = get(&format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=12&language=en&format=json",
        escape(words.trim())
    ))?;
    Ok(places(&v))
}
fn places(v: &Value) -> Vec<Place> {
    let all = v["results"].as_array().cloned().unwrap_or_default();
    all.iter()
        .filter_map(|r| {
            let area: Vec<&str> = [&r["admin1"], &r["country"]]
                .into_iter()
                .filter_map(Value::as_str)
                .filter(|a| !a.is_empty())
                .collect();
            Some(Place {
                name: r["name"].as_str()?.into(),
                area: area.join(", "),
                lat: r["latitude"].as_f64()?,
                lon: r["longitude"].as_f64()?,
            })
        })
        .collect()
}

#[derive(Default)]
struct Kept {
    places: Vec<Place>,
    now: usize,
    fahrenheit: bool,
}
impl Kept {
    fn read(text: &str) -> Option<Kept> {
        let v: Value = serde_json::from_str(text).ok()?;
        let places: Vec<Place> = (v["places"].as_array()?.iter())
            .filter_map(Place::read)
            .collect();
        Some(Kept {
            now: (v["now"].as_u64().unwrap_or(0) as usize).min(places.len().saturating_sub(1)),
            fahrenheit: v["fahrenheit"].as_bool().unwrap_or(false),
            places,
        })
    }
}
/// The last answer, if it is about this place.
fn last(dir: &Path, p: &Place) -> Option<Report> {
    let text = std::fs::read_to_string(dir.join("apps/weather-last.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let of = Place::read(&v["place"])?;
    Report::read(&v["report"], v["at"].as_i64()?).filter(|_| of.same(p))
}
fn keep(dir: &Path, p: &Place, v: &Value, at: i64) {
    let text = json!({"place": p.saved(), "at": at, "report": v}).to_string();
    // Without it, only the widget has nothing to show.
    let _ = write(&dir.join("apps/weather-last.json"), text.as_bytes());
}

/// What the widget shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Glance {
    pub place: String,
    pub warm: String,
    pub words: &'static str,
    pub range: String,
    pub sky: Sky,
    /// The hours after this one: the hour, the sky and how warm.
    pub hours: Vec<(u32, Sky, String)>,
    /// Today and the days after: the date, the sky, the highest and the lowest.
    pub days: Vec<(String, Sky, String, String)>,
}
pub fn glance(dir: &Path) -> Option<Glance> {
    let k = Kept::read(&std::fs::read_to_string(dir.join("apps/weather.json")).ok()?)?;
    let p = k.places.get(k.now)?;
    let r = last(dir, p)?;
    // A forecast has the hour that is now, also when the answer is from this morning.
    if !still() && seconds() - r.at > 12 * 3600 {
        return None;
    }
    let gone = if still() {
        0
    } else {
        (seconds() - r.at).max(0) / 3600
    };
    let (warm, code, day) = match r.hours.get(gone as usize).filter(|_| gone > 0) {
        Some(h) => (h.warm, h.code, h.day),
        None => (r.warm, r.code, r.day),
    };
    let (words, sky) = sky(code, day);
    let deg = |v| degrees(v, k.fahrenheit);
    Some(Glance {
        place: p.name.clone(),
        warm: deg(warm),
        words,
        range: (r.days.first())
            .map_or_else(String::new, |d| format!("{} / {}", deg(d.high), deg(d.low))),
        sky,
        hours: (r.hours.iter().skip(gone as usize + 1).take(6))
            .filter_map(|h| {
                let hour = h.at.get(11..13)?.parse().ok()?;
                Some((hour, self::sky(h.code, h.day).1, deg(h.warm)))
            })
            .collect(),
        days: (r.days.iter().take(5))
            .map(|d| {
                let sky = self::sky(d.code, true).1;
                (d.date.clone(), sky, deg(d.high), deg(d.low))
            })
            .collect(),
    })
}
/// Asks again for the widget, on a thread and only when what is there is old. Without a place nobody is asked.
pub fn freshen(dir: &Path) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    static TRIED: Mutex<i64> = Mutex::new(0);
    if still() {
        return;
    }
    let text = std::fs::read_to_string(dir.join("apps/weather.json")).ok();
    let Some(p) = text
        .and_then(|t| Kept::read(&t))
        .and_then(|k| k.places.get(k.now).cloned())
    else {
        return;
    };
    if last(dir, &p).is_some_and(|r| seconds() - r.at < OLD) {
        return;
    }
    // Without a network there is no use in trying every minute.
    let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    if seconds() - *tried < 5 * 60 || BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    *tried = seconds();
    let dir = dir.to_owned();
    let job = move || {
        if let Ok(v) = ask(&p)
            && Report::read(&v, 0).is_some()
        {
            keep(&dir, &p, &v, seconds());
        }
        BUSY.store(false, Ordering::Relaxed);
    };
    if std::thread::Builder::new()
        .name(WORK.into())
        .spawn(job)
        .is_err()
    {
        BUSY.store(false, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Weather {
    kept: Kept,
    /// The file makes no sense: it stays as it is.
    broken: bool,
    report: Option<Report>,
    busy: bool,
    said: String,
    /// When it was asked last, whether or not that went well.
    asked: i64,
    /// Someone looks for a place: the words, and what was found for them.
    words: Option<String>,
    found: Vec<Place>,
    looked: String,
}
struct Came(Place, Result<Value, String>);
struct Places(String, Result<Vec<Place>, String>);

impl Weather {
    fn place(&self) -> Option<&Place> {
        self.kept.places.get(self.kept.now)
    }
    fn save(&self, cx: &mut Cx) {
        if !self.broken {
            let places: Vec<Value> = self.kept.places.iter().map(Place::saved).collect();
            let v =
                json!({"places": places, "now": self.kept.now, "fahrenheit": self.kept.fahrenheit});
            cx.store("weather", &v.to_string());
        }
    }
    fn ask(&mut self, cx: &mut Cx) {
        let Some(p) = self.place().cloned() else {
            return;
        };
        self.asked = seconds();
        if still() {
            return;
        }
        self.busy = true;
        cx.work(move || {
            let r = ask(&p);
            Came(p, r)
        });
    }
    /// Another place, or the first one.
    fn turn(&mut self, cx: &mut Cx) {
        self.said.clear();
        self.report = self.place().and_then(|p| last(cx.cfg.dir(), p));
        if self.report.as_ref().is_none_or(|r| seconds() - r.at > OLD) {
            self.ask(cx);
        }
    }
    fn choosing(&self, v: &mut View) {
        v.title = "Places".into();
        v.back = !self.kept.places.is_empty();
        v.body.push(Item::Field {
            id: WORDS,
            hint: "Search for a town".into(),
            text: self.words.clone().unwrap_or_default(),
            secret: false,
            lines: 1,
            digits: false,
        });
        for (i, p) in self.found.iter().enumerate() {
            v.body.push(Item::Row(Row {
                glyph: "place",
                title: mine(&p.name),
                sub: p.area.clone(),
                msg: Some((FOUND, i as i64)),
                ..Default::default()
            }));
        }
        if !self.said.is_empty() {
            v.body.push(Item::text(self.said.clone()));
        } else if self.busy {
            v.body.push(Item::text("Looking…"));
        } else if self.found.is_empty() {
            v.body.push(Item::text(
                "Open-Meteo.com is asked for the towns and the weather. It learns which towns you look at, not where you are.",
            ));
        }
        if !self.kept.places.is_empty() && self.found.is_empty() {
            v.body.push(Item::Head("Your places".into()));
            for (i, p) in self.kept.places.iter().enumerate() {
                v.body.push(Item::Row(Row {
                    glyph: "place",
                    title: mine(&p.name),
                    sub: p.area.clone(),
                    msg: Some((PLACE, i as i64)),
                    end: End::Buttons(vec![("delete", (DROP, i as i64))]),
                    ..Default::default()
                }));
            }
        }
        v.body.push(Item::Head("Units".into()));
        let f = self.kept.fahrenheit;
        v.body.push(Item::Chips {
            title: String::new(),
            list: vec![
                ("°C, km/h".into(), !f, (UNITS, 0)),
                ("°F, mph".into(), f, (UNITS, 1)),
            ],
        });
    }
}

impl App for Weather {
    fn opened(&mut self, _: &str, cx: &mut Cx) {
        if let Some(t) = cx.load("weather") {
            match Kept::read(&t) {
                Some(k) => self.kept = k,
                None => self.broken = true,
            }
        }
        if self.kept.places.is_empty() {
            self.words = Some(String::new());
        }
        self.turn(cx);
    }
    fn view(&mut self, cx: &Cx) -> View {
        let mut v = View::default();
        if self.words.is_some() {
            self.choosing(&mut v);
            return v;
        }
        let f = self.kept.fahrenheit;
        v.title = "Weather".into();
        v.actions = vec![("replay", (DO, AGAIN)), ("place", (DO, ADD))];
        if self.kept.places.len() > 1 {
            let list = (self.kept.places.iter().enumerate())
                .map(|(i, p)| (p.name.clone(), i == self.kept.now, (PLACE, i as i64)))
                .collect();
            v.body.push(Item::Chips {
                title: String::new(),
                list,
            });
        }
        let Some(r) = &self.report else {
            let text = if self.said.is_empty() {
                "Asking for the weather…"
            } else {
                &self.said
            };
            v.empty = Some(("language", text.into()));
            return v;
        };
        let deg = |c| degrees(c, f);
        let (words, _) = sky(r.code, r.day);
        let today = r.days.first();
        v.body.push(Item::Hero {
            top: self.place().map(|p| p.name.clone()).unwrap_or_default(),
            name: format!("{}  {words}", deg(r.warm)),
            sub: format!("Feels like {}", deg(r.feels))
                + &today.map_or_else(String::new, |d| {
                    format!(", between {} and {}", deg(d.low), deg(d.high))
                }),
        });
        let clock24 = cx.cfg.on("clock24");
        let px = (44.0 * cx.k).round() as i32;
        v.body.push(Item::Head("Next hours".into()));
        let cols = if cx.wide { 8 } else { 4 };
        v.body.push(Item::Cells {
            cols,
            high: 84.0,
            gap: 6.0,
            list: (r.hours.iter().skip(1).step_by(if cx.wide { 1 } else { 2 }))
                .take(8)
                .map(|h| Cell {
                    pic: Some(picture(sky(h.code, h.day).1, px)),
                    label: format!("{}  {}", hour(&h.at, clock24), deg(h.warm)),
                    ..Default::default()
                })
                .collect(),
        });
        let tile = |glyph, title: &str, value: String, meter| Tile {
            glyph,
            title: title.into(),
            value,
            meter,
        };
        let (wind, unit) = if f {
            (r.wind / 1.609344, "mph")
        } else {
            (r.wind, "km/h")
        };
        let rain = r.hours.first().map_or(0, |h| h.rain);
        let mut tiles = vec![
            tile("speed", "Wind", format!("{wind:.0} {unit}"), None),
            tile(
                "blur_on",
                "Humidity",
                format!("{} %", r.damp),
                Some(r.damp as f32 / 100.0),
            ),
            tile(
                "download",
                "Chance of rain",
                format!("{rain} %"),
                Some(rain as f32 / 100.0),
            ),
        ];
        // The sun does next what comes next: `r.hours` starts with the hour that is now there.
        if let (Some(d), Some(h)) = (today, r.hours.first()) {
            let now = h.at.split('T').nth(1).unwrap_or("");
            let (title, at) = match r.days.get(1) {
                _ if now < d.rise.as_str() => ("Sunrise", &d.rise),
                Some(next) if now >= d.set.as_str() => ("Sunrise", &next.rise),
                _ => ("Sunset", &d.set),
            };
            tiles.push(tile("light_mode", title, hour(at, clock24), None));
        }
        v.body.push(Item::Gap(8.0));
        v.body.push(Item::Tiles(tiles));
        v.body.push(Item::Head("Next days".into()));
        for (i, d) in r.days.iter().enumerate() {
            let (words, s) = sky(d.code, true);
            v.body.push(Item::Row(Row {
                pic: Some(picture(s, px)),
                title: if i == 0 {
                    "Today".into()
                } else {
                    weekday(&d.date)
                },
                sub: if d.rain >= 10 {
                    format!("{words}, rain {} %", d.rain)
                } else {
                    words.into()
                },
                end: End::Text(format!("{} / {}", deg(d.high), deg(d.low))),
                ..Default::default()
            }));
        }
        v.body
            .push(Item::text("Weather data by Open-Meteo.com, CC BY 4.0"));
        v.said = self.said.clone();
        v
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            (DO, ADD) => {
                (self.words, self.found) = (Some(String::new()), vec![]);
                self.said.clear();
                cx.out.push(Out::Top);
            }
            (DO, AGAIN) if !self.busy => {
                self.said.clear();
                self.ask(cx);
            }
            (PLACE, i) if (i as usize) < self.kept.places.len() => {
                (self.kept.now, self.words) = (i as usize, None);
                cx.focus(None);
                self.save(cx);
                self.turn(cx);
                cx.out.push(Out::Top);
            }
            (FOUND, i) => {
                let Some(p) = self.found.get(i as usize).cloned() else {
                    return;
                };
                let at = self.kept.places.iter().position(|o| o.same(&p));
                self.kept.now = at.unwrap_or_else(|| {
                    self.kept.places.push(p);
                    self.kept.places.len() - 1
                });
                (self.words, self.found) = (None, vec![]);
                cx.focus(None);
                self.save(cx);
                self.turn(cx);
                cx.out.push(Out::Top);
            }
            (DROP, i) if (i as usize) < self.kept.places.len() => {
                let i = i as usize;
                self.kept.places.remove(i);
                if self.kept.now >= i {
                    self.kept.now = self.kept.now.saturating_sub(1);
                }
                self.save(cx);
                self.turn(cx);
            }
            (UNITS, f) => {
                self.kept.fahrenheit = f == 1;
                self.save(cx);
            }
            _ => {}
        }
    }
    fn text(&mut self, _: u16, t: String, _: &mut Cx) {
        if self.words.is_some() {
            self.words = Some(t);
        }
    }
    fn enter(&mut self, _: u16, cx: &mut Cx) {
        let words = self.words.clone().unwrap_or_default().trim().to_owned();
        if words.chars().count() < 2 || still() {
            return;
        }
        cx.focus(None);
        self.said.clear();
        self.found.clear();
        (self.busy, self.looked) = (true, words.clone());
        cx.work(move || {
            let r = search(&words);
            Places(words, r)
        });
    }
    fn back(&mut self, cx: &mut Cx) -> bool {
        cx.focus(None);
        if self.words.is_none() || self.kept.places.is_empty() {
            return false;
        }
        (self.words, self.found) = (None, vec![]);
        self.said.clear();
        true
    }
    fn done(&mut self, r: Done, cx: &mut Cx) {
        let r = match r.downcast::<Came>() {
            Ok(c) => {
                let Came(p, answer) = *c;
                // About a place that was left meanwhile.
                if !self.place().is_some_and(|o| o.same(&p)) {
                    return;
                }
                self.busy = false;
                match answer.map(|v| (Report::read(&v, seconds()), v)) {
                    Ok((Some(r), v)) => {
                        keep(cx.cfg.dir(), &p, &v, r.at);
                        self.report = Some(r);
                        self.said.clear();
                    }
                    Ok(_) => self.said = "The answer about the weather makes no sense".into(),
                    Err(e) => self.said = e,
                }
                return;
            }
            Err(r) => r,
        };
        if let Ok(p) = r.downcast::<Places>()
            && p.0 == self.looked
        {
            self.busy = false;
            match p.1 {
                Ok(l) if l.is_empty() => self.said = "No town has that name".into(),
                Ok(l) => self.found = l,
                Err(e) => self.said = e,
            }
        }
    }
    fn every(&self) -> Option<f64> {
        Some(60.0)
    }
    fn beat(&mut self, cx: &mut Cx) {
        let old = self.report.as_ref().is_none_or(|r| seconds() - r.at > OLD);
        if old && !self.busy && self.words.is_none() && seconds() - self.asked > 300 {
            self.ask(cx);
        }
    }
    fn only_seen(&self) -> bool {
        true
    }
}

/// An answer as the service gives it, for tests and for the pictures of the handbook.
#[cfg(test)]
pub fn example() -> Value {
    let hours: Vec<String> = (0..48)
        .map(|h| format!("2026-12-{:02}T{:02}:00", 28 + h / 24, h % 24))
        .collect();
    let n = |f: fn(usize) -> f64| (0..48).map(f).collect::<Vec<_>>();
    json!({
        "current": {"time": "2026-12-28T14:15", "temperature_2m": 21.4, "apparent_temperature": 20.1, "relative_humidity_2m": 62, "is_day": 1, "weather_code": 2, "wind_speed_10m": 14.4},
        "hourly": {
            "time": hours,
            "temperature_2m": n(|h| 14.0 + (h % 24) as f64 / 3.0),
            "weather_code": (0..48).map(|h| [0, 2, 3, 61, 95, 71][h % 6]).collect::<Vec<_>>(),
            "precipitation_probability": n(|h| (h * 2) as f64).iter().map(|v| *v as i64).collect::<Vec<_>>(),
            "is_day": (0..48).map(|h| i64::from((6..19).contains(&(h % 24)))).collect::<Vec<_>>(),
        },
        "daily": {
            "time": ["2026-12-28", "2026-12-29"],
            "weather_code": [2, 61],
            "temperature_2m_max": [24.2, 19.0], "temperature_2m_min": [13.6, -0.3],
            "sunrise": ["2026-12-28T06:09", "2026-12-29T06:10"], "sunset": ["2026-12-28T19:41", "2026-12-29T19:42"],
            "precipitation_probability_max": [5, 80],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_understood() {
        let r = Report::read(&example(), 7).unwrap();
        assert_eq!((r.at, r.damp, r.code, r.day), (7, 62, 2, true));
        // From the hour that is now, a day long.
        assert_eq!(r.hours[0].at, "2026-12-28T14:00");
        assert_eq!(r.hours.len(), 24);
        assert_eq!((r.days.len(), r.days[1].rise.as_str()), (2, "06:10"));
        assert!(Report::read(&json!({"error": true}), 0).is_none());
        assert!(Report::read(&json!({"current": {"time": "é"}}), 0).is_none());
    }
    #[test]
    fn numbers_as_people_write_them() {
        assert_eq!(degrees(-0.3, false), "0°");
        assert_eq!(degrees(-7.6, false), "−8°");
        assert_eq!(degrees(21.4, true), "71°");
        assert_eq!(hour("2026-12-28T00:00", false), "12 AM");
        assert_eq!(hour("06:09", false), "6:09 AM");
        assert_eq!(hour("2026-12-28T14:00", true), "14:00");
        assert_eq!(weekday("2026-12-28"), "Monday");
    }
    #[test]
    fn every_sky_has_a_picture() {
        for code in [0, 1, 3, 45, 61, 71, 95] {
            for day in [true, false] {
                let p = picture(sky(code, day).1, 48);
                assert!(p.0.px.iter().any(|p| p >> 24 > 200), "{code}");
                // Cells show it whole only when nothing is in its corner.
                assert_eq!(p.0.px[0] >> 24, 0, "{code}");
            }
        }
    }
    #[test]
    fn towns_have_an_area() {
        let v = json!({"results": [
            {"name": "Lima", "admin1": "Lima Province", "country": "Peru", "latitude": -12.04, "longitude": -77.03},
            {"name": "Nowhere"},
        ]});
        let l = places(&v);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].area, "Lima Province, Peru");
        assert!(places(&json!({})).is_empty());
    }
    #[test]
    fn the_widget_reads_what_the_app_kept() {
        let dir = std::env::temp_dir().join(format!("pshell-weather-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(glance(&dir).is_none());
        let p = Place {
            name: "Lima".into(),
            area: String::new(),
            lat: -12.04,
            lon: -77.03,
        };
        let v = json!({"places": [p.saved()], "now": 5, "fahrenheit": false}).to_string();
        write(&dir.join("apps/weather.json"), v.as_bytes()).unwrap();
        assert!(glance(&dir).is_none(), "nobody has answered yet");
        keep(&dir, &p, &example(), 1);
        let g = glance(&dir).unwrap();
        assert_eq!((g.place.as_str(), g.warm.as_str()), ("Lima", "21°"));
        assert_eq!((g.words, g.range.as_str()), ("Partly cloudy", "24° / 14°"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
