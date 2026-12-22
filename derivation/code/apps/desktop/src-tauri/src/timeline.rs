use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SECTION: usize = 0;
pub const KEY: usize = 1;
pub const TEMPO: usize = 2;
pub const METER: usize = 3;
pub const SECTIONS: [&str; 10] = [
    "Intro",
    "Verse",
    "Pre-Chorus",
    "Chorus",
    "Bridge",
    "Interlude",
    "Solo",
    "Break",
    "Outro",
    "Section 1",
];
pub const PITCHES: [&str; 12] = [
    "C", "D♭", "D", "E♭", "E", "F", "G♭", "G", "A♭", "A", "B♭", "B",
];
const METERS: [(u32, u32); 6] = [(2, 4), (3, 4), (4, 4), (6, 8), (9, 8), (12, 8)];
pub const DEFAULTS: [u16; 4] = [9, 0, 108, 2];
pub type Maps = [BTreeMap<u32, u16>; 4];

pub fn valid(kind: usize, value: u16) -> bool {
    match kind {
        SECTION => usize::from(value) < SECTIONS.len(),
        METER => usize::from(value) < METERS.len(),
        _ => false,
    }
}

pub fn value(maps: &Maps, kind: usize, at: u32) -> u16 {
    maps[kind]
        .range(..=at)
        .next_back()
        .map_or(DEFAULTS[kind], |(_, &value)| value)
}

pub fn label(kind: usize, value: u16) -> String {
    match kind {
        SECTION => SECTIONS[usize::from(value)].into(),
        KEY => format!(
            "{} {}",
            PITCHES[usize::from(value % 12)],
            if value < 12 { "major" } else { "minor" }
        ),
        TEMPO => format!("{value} BPM"),
        METER => {
            let (count, unit) = METERS[usize::from(value)];
            format!("{count}/{unit}")
        }
        _ => unreachable!(),
    }
}

#[derive(Serialize)]
pub struct EventView {
    pub at: u32,
    pub kind: usize,
    pub value: u16,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modulation: Option<Modulation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tempo_change: Option<TempoChange>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "camelCase", deny_unknown_fields)]
pub enum TempoChange {
    Addition { amount: i16 },
    Rate { percent: u16 },
}

pub fn checked_bpm(bpm: i32) -> Result<u16, String> {
    if (10..=250).contains(&bpm) {
        Ok(bpm as u16)
    } else {
        Err("Tempo edit would leave a BPM outside 10–250.".into())
    }
}

impl TempoChange {
    pub fn resolve(self, previous: u16) -> Result<u16, String> {
        let previous = i32::from(previous);
        checked_bpm(match self {
            Self::Addition { amount } => previous + i32::from(amount),
            Self::Rate { percent } => previous * i32::from(percent) / 100,
        })
    }

    pub fn label(self) -> String {
        match self {
            Self::Addition { amount } => format!("{amount:+} BPM"),
            Self::Rate { percent } => format!("{percent}%"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "camelCase", deny_unknown_fields)]
pub enum Modulation {
    Fifths { amount: i8 },
    Parallel,
    Relative,
    Semitones { amount: i8 },
}

impl Modulation {
    pub fn valid(self) -> bool {
        match self {
            Self::Fifths { amount } | Self::Semitones { amount } => (-3..=3).contains(&amount),
            _ => true,
        }
    }

    pub fn resolve(self, previous: u16) -> u16 {
        let minor = previous >= 12;
        let (delta, next_minor) = match self {
            Self::Fifths { amount } => (i16::from(amount) * 7, minor),
            Self::Parallel => (0, !minor),
            Self::Relative => (if minor { 3 } else { -3 }, !minor),
            Self::Semitones { amount } => (i16::from(amount), minor),
        };
        ((previous % 12) as i16 + delta).rem_euclid(12) as u16 + if next_minor { 12 } else { 0 }
    }

    pub fn label(self) -> String {
        match self {
            Self::Fifths { amount } => format!("Fifths {amount:+}"),
            Self::Parallel => "Parallel key".into(),
            Self::Relative => "Relative key".into(),
            Self::Semitones { amount } => format!("Semitones {amount:+}"),
        }
    }
}

#[derive(Serialize)]
pub struct Mark {
    pub at: u32,
    bar: Option<u32>,
}

impl Mark {
    #[cfg(test)]
    pub fn is_bar(&self) -> bool {
        self.bar.is_some()
    }
}

// Meter changes begin a new bar, including when the previous bar was partial.
pub fn marks(maps: &Maps, from: u32, through: u32) -> Vec<Mark> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut bar = 1;
    let mut meter = DEFAULTS[METER];
    for (end, next) in maps[METER]
        .range(..=through)
        .map(|(&at, &value)| (at, value))
        .chain([(through + 1, meter)])
    {
        let (count, unit) = METERS[usize::from(meter)];
        let step = if unit == 8 { 6 } else { 4 };
        let length = count * 16 / unit;
        if end > from && start < end {
            let first = from.saturating_sub(start).div_ceil(step);
            for at in (start + first * step..end).step_by(step as usize) {
                let offset = at - start;
                result.push(Mark {
                    at,
                    bar: (offset % length == 0).then_some(bar + offset / length),
                });
            }
        }
        bar += (end - start).div_ceil(length);
        start = end;
        meter = next;
    }
    result
}

pub fn measure_length(meter: u16) -> u32 {
    let (count, unit) = METERS[usize::from(meter)];
    count * 16 / unit
}

pub fn beat_length(meter: u16) -> u32 {
    if METERS[usize::from(meter)].1 == 8 {
        6
    } else {
        4
    }
}

#[derive(Serialize)]
pub struct DurationFactor {
    pub at: u32,
    pub length: u32,
}

pub fn duration_factors(
    maps: &Maps,
    start: u32,
    end: u32,
    from: u32,
    through: u32,
) -> Vec<DurationFactor> {
    let meters = &maps[METER];
    let (mut origin, mut meter) = meters
        .range(..=start)
        .next_back()
        .map_or((0, DEFAULTS[METER]), |(&at, &value)| (at, value));
    let mut factors = Vec::new();
    let mut at = start;
    for (boundary, next_meter) in meters
        .range((start + 1)..end)
        .map(|(&at, &value)| (at, value))
        .chain([(end, meter)])
    {
        let beat = beat_length(meter);
        while at < boundary && at <= through {
            let offset = at - origin;
            let remaining = boundary - at;
            let length = if offset % beat == 0 && remaining >= beat {
                beat
            } else if offset % 2 == 0 && remaining >= 2 {
                2
            } else {
                1
            };
            if at + length > from {
                factors.push(DurationFactor { at, length });
            }
            at += length;
        }
        if at > through {
            break;
        }
        origin = boundary;
        meter = next_meter;
    }
    factors
}

pub fn is_beat_boundary(maps: &Maps, at: u32) -> bool {
    let (start, meter) = maps[METER]
        .range(..=at)
        .next_back()
        .map_or((0, DEFAULTS[METER]), |(&start, &meter)| (start, meter));
    (at - start) % beat_length(meter) == 0
}
