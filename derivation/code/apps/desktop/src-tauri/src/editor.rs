use crate::timeline::{self, EventView, Maps, Modulation, TempoChange, KEY, METER, SECTION, TEMPO};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod project;
mod pronunciation;
mod structure;
mod tracks;
use tracks::{default_volume, Instrument, Track, TrackInfo, ACCOMPANIMENT, FIRST_TRACK};
pub use tracks::{MidiMethod, TrackId};

const LIMIT: u32 = 16_384;
const CHORD_TAIL_LIMIT: i8 = 2;
const NOTE_OUTSIDE_OUTLINE: &str =
    "The note must fit within the outline. Add or extend a block in Outline.";
const BAR: u32 = 16;
const ROMAN: [&str; 7] = ["Ⅰ", "Ⅱ", "Ⅲ", "Ⅳ", "Ⅴ", "Ⅵ", "Ⅶ"];
const SCALE: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const MAJOR_TRIADS: [&str; 7] = ["", "m", "m", "", "", "m", "m-5"];
const SEVENTHS: [&str; 7] = ["M7", "m7", "m7", "M7", "7", "m7", "m7-5"];
const MINOR_TRIADS: [&str; 7] = ["m", "m-5", "", "m", "7", "", ""];
const MINOR_SEVENTHS: [&str; 7] = ["m7", "m7-5", "M7", "m7", "7", "M7", "7"];
const MINOR_SCALE: [u8; 7] = [0, 2, 3, 5, 7, 8, 10];
const SHARP_PITCHES: [&str; 12] = [
    "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
];

fn bass_pitch(encoded: u8) -> u8 {
    encoded / 2
}
const GROUPS: &[&[&str]] = &[
    &["", "m", "sus4", "sus2", "dim", "aug", "m-5"],
    &[
        "7", "M7", "m7", "mmaj7", "m7-5", "7sus4", "dim7", "aug7", "6", "m6", "add9", "madd9",
    ],
    &["9", "m9", "M9"],
    &["11", "m11"],
    &["13", "m13"],
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Degree {
    index: usize,
    accidental: i8,
    symbol: &'static str,
}

impl Degree {
    fn related(self) -> [Option<&'static str>; 4] {
        let group = GROUPS
            .iter()
            .find(|group| group.contains(&self.symbol))
            .unwrap();
        let index = group.iter().position(|s| *s == self.symbol).unwrap();
        let (lower, upper) = match self.symbol {
            "" => (None, Some("7")),
            "m" => (None, Some("m7")),
            "sus4" => (None, Some("7sus4")),
            "dim" => (None, Some("dim7")),
            "aug" => (None, Some("aug7")),
            "7" => (Some(""), Some("9")),
            "M7" => (Some(""), Some("M9")),
            "m7" => (Some("m"), Some("m9")),
            "mmaj7" => (Some("m"), None),
            "m7-5" => (Some("m-5"), None),
            "7sus4" => (Some("sus4"), None),
            "dim7" => (Some("dim"), None),
            "aug7" => (Some("aug"), None),
            "add9" => (Some(""), None),
            "madd9" => (Some("m"), None),
            "9" => (Some("7"), Some("11")),
            "m9" => (Some("m7"), Some("m11")),
            "M9" => (Some("M7"), None),
            "11" => (Some("9"), Some("13")),
            "m11" => (Some("m9"), Some("m13")),
            "13" => (Some("11"), None),
            "m13" => (Some("m11"), None),
            _ => (None, None),
        };
        [
            index.checked_sub(1).map(|i| group[i]),
            group.get(index + 1).copied(),
            lower,
            upper,
        ]
    }

    fn label(self) -> String {
        let accidental = match self.accidental {
            1 => "#",
            -1 => "♭",
            _ => "",
        };
        format!("{accidental}{}{}", ROMAN[self.index], self.symbol)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    id: u32,
    pub(crate) start: u32,
    end: u32,
    pitch: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pron: Option<String>,
}

#[derive(Deserialize)]
pub struct NoteRef {
    at: u32,
    id: u32,
}

#[derive(Clone, Copy, Serialize)]
struct PlaybackNote {
    start: u32,
    end: u32,
    pitch: u8,
}

impl Note {
    fn playback_from(&self, start: u32) -> PlaybackNote {
        PlaybackNote {
            start: self.start.max(start),
            end: self.end,
            pitch: self.pitch,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Slot {
    degree: Option<Degree>,
    tail_offset: i8,
    bass: Option<u8>,
    tail: u32,
}

impl Slot {
    fn new(tail: u32) -> Self {
        Self {
            degree: None,
            tail_offset: 0,
            bass: None,
            tail,
        }
    }
    fn sounding_end(self, end: u32) -> i64 {
        i64::from(end) + i64::from(self.tail_offset)
    }
}

#[derive(Serialize)]
struct ChordView {
    start: u32,
    end: u32,
    has_boundary_event: bool,
    sounding: u32,
    sounding_end: u32,
    tail_offset: i8,
    pitch_classes: u16,
    borrowed: bool,
    root_pitch_class: Option<u8>,
    bass: Option<u8>,
    bass_choices: Vec<BassChoice>,
    label: String,
    resolved: String,
    related: [Option<String>; 4],
}

#[derive(Serialize)]
struct BassChoice {
    index: u8,
    alternate_index: Option<u8>,
    label: String,
    alternate_label: Option<String>,
    pitch_name: &'static str,
    alternate_pitch_name: Option<&'static str>,
    is_root: bool,
}

#[derive(Serialize)]
struct NoteView {
    #[serde(flatten)]
    note: Note,
    scale_degree: &'static str,
    in_scale: bool,
    chromatic_chord_tone: bool,
    duration_factors: Vec<timeline::DurationFactor>,
}

#[derive(Serialize)]
pub struct View {
    pub(crate) transposition: Option<Transposition>,
    pub(crate) meter_move_target: Option<u32>,
    pub(crate) edited_note: Option<Note>,
    note_previous: Option<Note>,
    note_here: Option<Note>,
    note_next: Option<Note>,
    note_end_meter: Option<u16>,
    chord_start: u32,
    chord_beat_length: u32,
    previous_chord: Option<u32>,
    next_chord: Option<u32>,
    previous_section: Option<u32>,
    next_section: Option<u32>,
    block_jumps: BlockJumps,
    chord_end: u32,
    outline_end: u32,
    outline_end_meter: (u32, u16),
    chords: Vec<ChordView>,
    tracks: Vec<TrackInfo>,
    track_id: TrackId,
    accompaniment_muted: bool,
    accompaniment_volume: u8,
    solo_track: Option<TrackId>,
    notes: Vec<NoteView>,
    end: u32,
    undo: bool,
    redo: bool,
    events: Vec<EventView>,
    key_regions: Vec<(u32, u16)>,
    marks: Vec<timeline::Mark>,
    context: [EventView; 4],
}

#[derive(Serialize)]
struct BlockJumps {
    previous_section: u32,
    next_section: u32,
    previous_event: u32,
    next_event: u32,
}

#[derive(Serialize)]
pub struct Preview {
    tracks: Vec<TrackPreview>,
    accompaniment_volume: u8,
    keys: Vec<PlaybackNote>,
    bass: Vec<PlaybackNote>,
    tempos: Vec<(u32, u16)>,
    start: u32,
    end: u32,
}

#[derive(Serialize)]
struct TrackPreview {
    instrument: Instrument,
    volume: u8,
    notes: Vec<PlaybackNote>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PitchConstraint {
    Scale,
    Chord,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransposeDirection {
    Nearest,
    Up,
    Down,
}

#[derive(Serialize)]
pub struct Transposition {
    semitones: i16,
    tracks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Edit {
    InsertChord {
        at: u32,
        #[serde(default)]
        length: Option<u32>,
        #[serde(default)]
        allow_removal: bool,
    },
    DeleteChord {
        at: u32,
        keep_modulation: bool,
        #[serde(default)]
        allow_removal: bool,
    },
    DeleteChordRange {
        first: u32,
        last: u32,
        #[serde(default)]
        allow_removal: bool,
    },
    SplitChord {
        at: u32,
        boundary: u32,
    },
    MergeChords {
        left: u32,
        right: u32,
    },
    SetDegree {
        at: u32,
        index: usize,
        seventh: bool,
    },
    ChangeSymbol {
        at: u32,
        direction: usize,
    },
    ChangeRoot {
        at: u32,
        direction: i8,
    },
    SetEvent {
        at: u32,
        lane: usize,
        value: u16,
    },
    SetSectionName {
        at: u32,
        name: String,
    },
    SetInitialKey {
        value: u16,
    },
    SetInitialKeyFollowing {
        value: u16,
        follow: TransposeDirection,
    },
    SetModulation {
        at: u32,
        modulation: Modulation,
    },
    SetInitialTempo {
        value: u16,
    },
    SetTempoChange {
        at: u32,
        change: TempoChange,
    },
    MoveEvent {
        at: u32,
        lane: usize,
        to: u32,
    },
    DeleteEvent {
        at: u32,
        lane: usize,
    },
    ResizeChord {
        at: u32,
        delta: i8,
        #[serde(default)]
        allow_removal: bool,
    },
    OffsetChordTail {
        at: u32,
        delta: i8,
    },
    SetBass {
        at: u32,
        index: Option<u8>,
    },
    InsertNote {
        at: u32,
        length: u32,
        pitch: u8,
    },
    DeleteNote {
        at: u32,
        id: u32,
    },
    DeleteNoteRange {
        from: NoteRef,
        to: NoteRef,
    },
    MoveNotePitch {
        from: NoteRef,
        to: NoteRef,
        direction: i8,
        constraint: PitchConstraint,
    },
    MoveNoteRange {
        from: NoteRef,
        to: NoteRef,
        delta: i32,
    },
    UpdateNote {
        at: u32,
        id: u32,
        start: u32,
        end: u32,
        pitch: u8,
    },
    SetNotePron {
        at: u32,
        id: u32,
        pron: Option<String>,
    },
    AddMidiTrack {
        name: String,
        method: MidiMethod,
        instrument: Option<String>,
    },
    RenameTrack {
        name: String,
        new_name: String,
    },
    SetTrackInstrument {
        name: String,
        instrument: Option<String>,
    },
    ToggleTrackMute {
        id: TrackId,
    },
    AdjustTrackVolume {
        id: TrackId,
        direction: i8,
    },
    ToggleTrackSolo {
        id: TrackId,
    },
    MoveTrack {
        id: TrackId,
        direction: i8,
    },
    DeleteTrack {
        id: TrackId,
    },
    Undo,
    Redo,
}

type Change<T> = (u32, Option<T>, Option<T>);
enum Delta {
    Splice(Box<structure::SpliceDelta>),
    Chord(Vec<Change<Slot>>),
    Note(TrackId, Option<Note>, Option<Note>),
    Notes(TrackId, Vec<Note>),
    NoteChanges(TrackId, Vec<(Note, Note)>),
    AddTrack(TrackInfo),
    DeleteTrack {
        id: TrackId,
        position: usize,
        removed: Option<Track>,
    },
    TrackMute {
        id: TrackId,
        muted: bool,
    },
    TrackVolume {
        id: TrackId,
        before: u8,
        after: u8,
    },
    TrackInfo {
        before: TrackInfo,
        after: TrackInfo,
    },
    TrackOrder {
        before: Vec<TrackId>,
        after: Vec<TrackId>,
    },
    Event(usize, Vec<Change<u16>>),
    SectionName {
        at: u32,
        before: Option<u16>,
        after: u16,
        added: Option<String>,
    },
    InitialMeterAndPlaceholder(Change<u16>, Change<Slot>),
    InitialKey {
        before: u16,
        after: u16,
        semitones: i16,
    },
    Modulation(Vec<Change<Modulation>>),
    InitialTempo {
        before: u16,
        after: u16,
    },
    Tempo(Vec<Change<TempoChange>>),
}

impl Delta {
    fn tempo_start(&self) -> Option<u32> {
        match self {
            Self::InitialTempo { .. } => Some(0),
            Self::Tempo(changes) => changes.iter().map(|change| change.0).min(),
            _ => None,
        }
    }
}

pub struct Editor {
    anchors: BTreeMap<u32, u32>,
    next_anchor: u32,
    chords: BTreeMap<u32, Slot>,
    tracks: BTreeMap<TrackId, Track>,
    track_order: Vec<TrackId>,
    next_track: TrackId,
    next_note: u32,
    accompaniment_muted: bool,
    accompaniment_volume: u8,
    solo_track: Option<TrackId>,
    undo: Vec<Delta>,
    redo: Vec<Delta>,
    events: Maps,
    section_names: Vec<String>,
    initial_key: u16,
    modulations: BTreeMap<u32, Modulation>,
    resolved_keys: BTreeMap<u32, u16>,
    initial_tempo: u16,
    tempo_changes: BTreeMap<u32, TempoChange>,
    resolved_tempos: BTreeMap<u32, u16>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            anchors: BTreeMap::from([(0, 0), (BAR, 1)]),
            next_anchor: 2,
            chords: BTreeMap::from([(0, Slot::new(BAR))]),
            tracks: BTreeMap::from([(FIRST_TRACK, Track::initial())]),
            track_order: vec![FIRST_TRACK],
            next_track: FIRST_TRACK + 1,
            next_note: 1,
            accompaniment_muted: false,
            accompaniment_volume: default_volume(),
            solo_track: None,
            undo: Vec::new(),
            redo: Vec::new(),
            events: std::array::from_fn(|_| BTreeMap::new()),
            section_names: timeline::SECTIONS
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            initial_key: 0,
            modulations: BTreeMap::new(),
            resolved_keys: BTreeMap::new(),
            initial_tempo: timeline::DEFAULTS[TEMPO],
            tempo_changes: BTreeMap::new(),
            resolved_tempos: BTreeMap::new(),
        }
    }
}

impl Editor {
    pub(crate) fn anchor_at(&self, at: u32) -> Option<u32> {
        self.anchors.get(&at).copied()
    }

    pub(crate) fn anchor_position(&self, id: u32) -> Option<u32> {
        self.anchors
            .iter()
            .find_map(|(&at, &anchor)| (anchor == id).then_some(at))
    }

    fn next(&self, at: u32) -> Option<(u32, Slot)> {
        self.chords
            .range((std::ops::Bound::Excluded(at), std::ops::Bound::Unbounded))
            .next()
            .map(|(&tick, &slot)| (tick, slot))
    }

    fn key_at(&self, at: u32) -> (u32, u16) {
        self.resolved_keys
            .range(..=at)
            .next_back()
            .map_or((0, self.initial_key), |(&at, &key)| (at, key))
    }

    fn event_label(&self, kind: usize, value: u16) -> String {
        if kind == SECTION {
            self.section_names[usize::from(value)].clone()
        } else {
            timeline::label(kind, value)
        }
    }

    fn valid_section_name(name: &str) -> bool {
        !name.trim().is_empty() && name.bytes().all(|byte| (b' '..=b'~').contains(&byte))
    }

    fn block_jumps(&self, start: u32, end: u32) -> BlockJumps {
        fn adjacent<T>(
            events: &BTreeMap<u32, T>,
            start: u32,
            end: u32,
            limit: u32,
            forward: bool,
        ) -> Option<u32> {
            if forward {
                events.range(end..limit).next().map(|(&at, _)| at)
            } else {
                events.range(..start).next_back().map(|(&at, _)| at)
            }
        }
        let limit = self.harmony_end();
        let last = *self.chords.last_key_value().expect("initial chord").0;
        let destination = |forward: bool, sections_only: bool| {
            let section = adjacent(&self.events[SECTION], start, end, limit, forward);
            let mut candidates = vec![section];
            if !sections_only {
                candidates.extend([
                    adjacent(&self.modulations, start, end, limit, forward),
                    adjacent(&self.tempo_changes, start, end, limit, forward),
                    adjacent(&self.events[METER], start, end, limit, forward),
                ]);
            }
            let events = candidates.into_iter().flatten();
            let event = if forward { events.min() } else { events.max() };
            event
                .and_then(|at| {
                    self.chords
                        .range(..=at)
                        .next_back()
                        .map(|(&block, _)| block)
                })
                .unwrap_or(if forward { last } else { 0 })
        };
        BlockJumps {
            previous_section: destination(false, true),
            next_section: destination(true, true),
            previous_event: destination(false, false),
            next_event: destination(true, false),
        }
    }

    fn chord_sounding_start(&self, at: u32) -> u32 {
        self.chords
            .range(..at)
            .next_back()
            .map_or(0, |(_, previous)| previous.sounding_end(at) as u32)
    }

    fn has_chord_boundary_event(&self, at: u32) -> bool {
        self.events.iter().any(|map| map.contains_key(&at))
            || self.modulations.contains_key(&at)
            || self.tempo_changes.contains_key(&at)
    }

    fn sounding_chord_pitch_classes(&self, at: u32) -> u16 {
        // An anticipated chord can start just before its nominal boundary.
        let latest_start = at + u32::from(CHORD_TAIL_LIMIT.unsigned_abs());
        self.chords
            .range(..=latest_start)
            .rev()
            .find(|&(&start, _)| self.chord_sounding_start(start) <= at)
            .map_or(0, |(&start, slot)| self.chord_pitch_classes(start, slot))
    }

    fn chord_pitch_classes(&self, start: u32, slot: &Slot) -> u16 {
        let Some(degree) = slot.degree else {
            return 0;
        };
        let root = self.degree_root(start, degree);
        crate::music::intervals(degree.symbol)
            .expect("validated chord symbol")
            .iter()
            .fold(0, |mask, tone| mask | (1 << ((root + tone) % 12)))
    }

    fn chord_is_borrowed(&self, start: u32, slot: &Slot) -> bool {
        if slot.degree.is_none() {
            return false;
        }
        let key = self.key_at(start).1;
        let tones = self.chord_pitch_classes(start, slot);
        (0..12).any(|pitch| pitch_class_matches(pitch, tones) && !pitch_is_in_scale(pitch, key))
            || slot
                .bass
                .is_some_and(|bass| !pitch_is_in_scale(bass_pitch(bass), key))
    }

    fn rebuild_keys(&mut self, from: u32) {
        let mut key = if from == 0 {
            self.initial_key
        } else {
            self.key_at(from - 1).1
        };
        drop(self.resolved_keys.split_off(&from));
        for (&at, &modulation) in self.modulations.range(from..) {
            key = modulation.resolve(key);
            self.resolved_keys.insert(at, key);
        }
    }

    fn key_view(&self, at: u32, value: u16) -> EventView {
        let modulation = self.modulations.get(&at).copied();
        let resolved = timeline::label(KEY, value);
        EventView {
            at,
            kind: KEY,
            value,
            label: modulation.map_or_else(
                || resolved.clone(),
                |change| format!("{} → {resolved}", change.label()),
            ),
            modulation,
            tempo_change: None,
        }
    }

    fn tempo_at(&self, at: u32) -> (u32, u16) {
        self.resolved_tempos
            .range(..=at)
            .next_back()
            .map_or((0, self.initial_tempo), |(&at, &bpm)| (at, bpm))
    }

    fn rebuild_tempos(&mut self, from: u32) -> Result<(), String> {
        let mut bpm = if from == 0 {
            self.initial_tempo
        } else {
            self.tempo_at(from - 1).1
        };
        let mut suffix = BTreeMap::new();
        for (&at, &change) in self.tempo_changes.range(from..) {
            bpm = change.resolve(bpm)?;
            suffix.insert(at, bpm);
        }
        drop(self.resolved_tempos.split_off(&from));
        self.resolved_tempos.append(&mut suffix);
        Ok(())
    }

    fn degree_root(&self, at: u32, degree: Degree) -> u8 {
        let tonic = self.key_at(at).1 % 12;
        (tonic as i16 + i16::from(SCALE[degree.index]) + i16::from(degree.accidental))
            .rem_euclid(12) as u8
    }

    fn degree_root_name(&self, at: u32, degree: Degree) -> &'static str {
        const SHARPS: [&str; 12] = [
            "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
        ];
        let pitch = usize::from(self.degree_root(at, degree));
        if degree.accidental > 0 {
            SHARPS[pitch]
        } else {
            timeline::PITCHES[pitch]
        }
    }

    fn bass_degree_label(&self, at: u32, encoded_bass: u8) -> String {
        let pitch = bass_pitch(encoded_bass);
        let prefer_sharp = encoded_bass % 2 == 1;
        let chromatic_spelling = matches!(pitch, 1 | 3 | 6 | 8 | 10);
        let tonic = self.key_at(at).1 % 12;
        let mut candidates = Vec::new();
        for (index, interval) in SCALE.iter().copied().enumerate() {
            let natural = ((tonic + u16::from(interval)) % 12) as u8;
            for accidental in [-1_i8, 0, 1] {
                if (i16::from(natural) + i16::from(accidental)).rem_euclid(12) == i16::from(pitch) {
                    candidates.push((index, accidental));
                }
            }
        }
        let chosen = candidates
            .iter()
            .copied()
            .filter(|(_, accidental)| chromatic_spelling && *accidental != 0)
            .find(|(_, accidental)| {
                if prefer_sharp {
                    *accidental > 0
                } else {
                    *accidental < 0
                }
            })
            .or_else(|| {
                (!chromatic_spelling)
                    .then(|| {
                        candidates
                            .iter()
                            .copied()
                            .find(|(_, accidental)| *accidental == 0)
                    })
                    .flatten()
            })
            .or_else(|| {
                candidates.iter().copied().find(|(_, accidental)| {
                    if prefer_sharp {
                        *accidental > 0
                    } else {
                        *accidental < 0
                    }
                })
            })
            .or_else(|| candidates.first().copied())
            .unwrap_or((0, 0));
        let accidental = match chosen.1 {
            1 => "#",
            -1 => "♭",
            _ => "",
        };
        format!("{accidental}{}", ROMAN[chosen.0])
    }

    fn change_root(&self, at: u32, direction: i8) -> Result<Option<Delta>, String> {
        if !matches!(direction, -1 | 1) {
            return Err("Invalid root direction.".into());
        }
        let mut slot = self.slot(at)?;
        let scale = SCALE;
        let degree = match slot.degree {
            None => Degree {
                index: 0,
                accidental: 0,
                symbol: "",
            },
            Some(old) => {
                let next =
                    i16::from(scale[old.index]) + i16::from(old.accidental) + i16::from(direction);
                if !(0..12).contains(&next) {
                    return Ok(None);
                }
                // Spell chromatic steps with sharps going up and flats going down.
                let index = if direction > 0 {
                    scale.iter().rposition(|&n| i16::from(n) <= next)
                } else {
                    scale.iter().position(|&n| i16::from(n) >= next)
                }
                .expect("chromatic step within the octave");
                Degree {
                    index,
                    accidental: (next - i16::from(scale[index])) as i8,
                    ..old
                }
            }
        };
        slot.degree = Some(degree);
        slot.bass = None;
        Ok(Some(self.chord_edit(at, slot)))
    }

    fn slot(&self, at: u32) -> Result<Slot, String> {
        self.chords
            .get(&at)
            .copied()
            .ok_or_else(|| "Select a chord slot first.".into())
    }

    fn chord_edit(&self, at: u32, next: Slot) -> Delta {
        Delta::Chord(vec![(at, self.chords.get(&at).copied(), Some(next))])
    }

    fn end(&self) -> u32 {
        let harmony = self.harmony_end();
        let events = self
            .events
            .iter()
            .filter_map(|map| map.last_key_value())
            .map(|(&tick, _)| tick + 1)
            .max()
            .unwrap_or(0);
        let last_modulation = self
            .modulations
            .last_key_value()
            .map_or(0, |(&at, _)| at + 1);
        harmony
            .max(
                self.tracks
                    .values()
                    .filter_map(|track| track.notes.last_key_value().map(|(_, note)| note.end))
                    .max()
                    .unwrap_or(0),
            )
            .max(events)
            .max(last_modulation)
            .max(
                self.tempo_changes
                    .last_key_value()
                    .map_or(0, |(&at, _)| at + 1),
            )
    }

    #[cfg(test)]
    fn view(&self, from: u32, through: u32, cursor: u32) -> Result<View, String> {
        self.view_track(from, through, cursor, FIRST_TRACK)
    }

    pub fn view_track(
        &self,
        from: u32,
        through: u32,
        cursor: u32,
        track_id: TrackId,
    ) -> Result<View, String> {
        if through < from || through - from > 512 || through > LIMIT + 512 || cursor > LIMIT {
            return Err("Invalid viewport.".into());
        }
        let first = self
            .chords
            .range(..=from.saturating_sub(8))
            .next_back()
            .map_or(from, |(&tick, _)| tick);
        let chords = self
            .chords
            .range(first..=through.saturating_add(8))
            .map(|(&start, slot)| {
                let degree = slot.degree;
                let root_pitch_class = degree.map(|d| self.degree_root(start, d));
                let next = self.next(start);
                let end = next.map_or(start + slot.tail, |(at, _)| at);
                let resolved = degree.map_or_else(String::new, |d| {
                    let mut label = format!("{}{}", self.degree_root_name(start, d), d.symbol);
                    if let Some(bass) = slot.bass {
                        label.push('/');
                        let pitch = bass_pitch(bass) as usize;
                        label.push_str(if bass % 2 == 1 {
                            SHARP_PITCHES[pitch]
                        } else {
                            timeline::PITCHES[pitch]
                        });
                    }
                    label
                });
                let label = degree.map_or_else(
                    || "N.C.".into(),
                    |d| {
                        let mut label = d.label();
                        if let Some(bass) = slot.bass {
                            label.push('/');
                            label.push_str(&self.bass_degree_label(start, bass));
                        }
                        label
                    },
                );
                ChordView {
                    start,
                    end,
                    has_boundary_event: self.has_chord_boundary_event(start),
                    sounding: self.chord_sounding_start(start),
                    sounding_end: slot.sounding_end(end) as u32,
                    tail_offset: slot.tail_offset,
                    pitch_classes: self.chord_pitch_classes(start, slot),
                    borrowed: self.chord_is_borrowed(start, slot),
                    root_pitch_class,
                    bass: slot.bass,
                    bass_choices: degree.map_or_else(Vec::new, |_| {
                        (0..12)
                            .map(|pitch| {
                                let has_enharmonic = matches!(pitch, 1 | 3 | 6 | 8 | 10);
                                let index = (pitch * 2) as u8;
                                BassChoice {
                                    index,
                                    alternate_index: has_enharmonic.then_some(index + 1),
                                    label: self.bass_degree_label(start, index),
                                    alternate_label: has_enharmonic
                                        .then(|| self.bass_degree_label(start, index + 1)),
                                    pitch_name: timeline::PITCHES[pitch as usize],
                                    alternate_pitch_name: has_enharmonic
                                        .then_some(SHARP_PITCHES[pitch as usize]),
                                    is_root: Some(pitch as u8) == root_pitch_class,
                                }
                            })
                            .collect()
                    }),
                    label,
                    resolved,
                    related: degree.map_or_else(
                        || std::array::from_fn(|_| None),
                        |d| {
                            d.related()
                                .map(|symbol| symbol.map(|symbol| Degree { symbol, ..d }.label()))
                        },
                    ),
                }
            })
            .collect();
        // Zero denotes the generated accompaniment, which has no editable notes.
        let track_id = if track_id == ACCOMPANIMENT {
            ACCOMPANIMENT
        } else {
            self.resolve_track(track_id)
        };
        let track = self.tracks.get(&track_id);
        let note_here = track.and_then(|track| {
            track
                .notes
                .range(..=cursor)
                .next_back()
                .filter(|(_, note)| note.end > cursor)
                .map(|(_, note)| note.clone())
        });
        let note_end_meter = note_here
            .as_ref()
            .map(|note| timeline::value(&self.events, METER, note.end));
        let notes = track.map_or_else(Vec::new, |track| {
            let first = track
                .notes
                .range(..from)
                .next_back()
                .filter(|(_, note)| note.end > from)
                .map_or(from, |(&tick, _)| tick);
            track
                .notes
                .range(first..=through)
                .map(|(_, note)| {
                    let key = self.key_at(note.start).1;
                    let in_scale = pitch_is_in_scale(note.pitch, key);
                    NoteView {
                        note: note.clone(),
                        scale_degree: scale_degree_label(note.pitch, key),
                        in_scale,
                        chromatic_chord_tone: !in_scale
                            && pitch_class_matches(
                                note.pitch,
                                self.sounding_chord_pitch_classes(note.start),
                            ),
                        duration_factors: timeline::duration_factors(
                            &self.events,
                            note.start,
                            note.end,
                            from,
                            through,
                        ),
                    }
                })
                .collect()
        });
        let (&chord_start, slot) = self
            .chords
            .range(..=cursor)
            .next_back()
            .expect("initial chord");
        let next_chord = self.next(chord_start).map(|(at, _)| at);
        let outline_end = self.harmony_end();
        let outline_end_meter = self.events[METER]
            .range(..outline_end)
            .next_back()
            .map_or((0, timeline::DEFAULTS[METER]), |(&at, &meter)| (at, meter));
        let key_regions = std::iter::once(self.key_at(from))
            .chain(
                self.resolved_keys
                    .range((
                        std::ops::Bound::Excluded(from),
                        std::ops::Bound::Included(through),
                    ))
                    .map(|(&at, &key)| (at, key)),
            )
            .collect();
        Ok(View {
            transposition: None,
            meter_move_target: None,
            edited_note: None,
            note_previous: track.and_then(|track| {
                track
                    .notes
                    .range(..cursor)
                    .next_back()
                    .map(|(_, note)| note.clone())
            }),
            note_here,
            note_end_meter,
            note_next: track.and_then(|track| {
                track
                    .notes
                    .range((
                        std::ops::Bound::Excluded(cursor),
                        std::ops::Bound::Unbounded,
                    ))
                    .next()
                    .map(|(_, note)| note.clone())
            }),
            chord_start,
            chord_beat_length: timeline::beat_length(timeline::value(
                &self.events,
                METER,
                chord_start,
            )),
            block_jumps: self
                .block_jumps(chord_start, next_chord.unwrap_or(chord_start + slot.tail)),
            previous_chord: self
                .chords
                .range(..chord_start)
                .next_back()
                .map(|(&at, _)| at),
            next_chord,
            previous_section: (cursor > 0).then(|| {
                self.events[SECTION]
                    .range(..cursor)
                    .next_back()
                    .map_or(0, |(&at, _)| at)
            }),
            next_section: self.events[SECTION]
                .range((
                    std::ops::Bound::Excluded(cursor),
                    std::ops::Bound::Unbounded,
                ))
                .next()
                .map(|(&at, _)| at),
            chord_end: next_chord.unwrap_or(chord_start + slot.tail),
            outline_end,
            outline_end_meter,
            chords,
            tracks: self
                .track_order
                .iter()
                .filter_map(|id| self.tracks.get(id).map(|track| track.info.clone()))
                .collect(),
            track_id,
            accompaniment_muted: self.accompaniment_muted,
            accompaniment_volume: self.accompaniment_volume,
            solo_track: self.solo_track,
            notes,
            end: self.end(),
            undo: !self.undo.is_empty(),
            redo: !self.redo.is_empty(),
            events: self
                .events
                .iter()
                .enumerate()
                .flat_map(|(kind, map)| {
                    let preceding = if kind == SECTION || kind == METER {
                        map.range(..from).next_back()
                    } else {
                        None
                    };
                    preceding.into_iter().chain(map.range(from..=through)).map(
                        move |(&at, &value)| EventView {
                            at,
                            kind,
                            value,
                            label: self.event_label(kind, value),
                            modulation: None,
                            tempo_change: None,
                        },
                    )
                })
                .chain(
                    self.resolved_keys
                        .range(from..=through)
                        .map(|(&at, &key)| self.key_view(at, key)),
                )
                .chain(
                    self.resolved_tempos
                        .range(from..=through)
                        .map(|(&at, &value)| {
                            let change = self.tempo_changes[&at];
                            EventView {
                                at,
                                kind: TEMPO,
                                value,
                                label: format!("{} → {value} BPM", change.label()),
                                modulation: None,
                                tempo_change: Some(change),
                            }
                        }),
                )
                .collect(),
            key_regions,
            marks: timeline::marks(&self.events, from, through),
            context: std::array::from_fn(|kind| {
                if kind == KEY {
                    let (at, value) = self.key_at(cursor);
                    return EventView {
                        at,
                        kind,
                        value,
                        label: self.event_label(kind, value),
                        modulation: None,
                        tempo_change: None,
                    };
                }
                if kind == TEMPO {
                    let (at, value) = self.tempo_at(cursor);
                    return EventView {
                        at,
                        kind,
                        value,
                        label: self.event_label(kind, value),
                        modulation: None,
                        tempo_change: None,
                    };
                }
                let (&at, &value) = self.events[kind]
                    .range(..=cursor)
                    .next_back()
                    .unwrap_or((&0, &timeline::DEFAULTS[kind]));
                EventView {
                    at,
                    kind,
                    value,
                    label: self.event_label(kind, value),
                    modulation: None,
                    tempo_change: None,
                }
            }),
        })
    }

    fn apply(&mut self, delta: &mut Delta, forward: bool) {
        fn write<T: Copy>(
            map: &mut BTreeMap<u32, T>,
            &(at, before, after): &Change<T>,
            forward: bool,
        ) {
            if let Some(value) = if forward { after } else { before } {
                map.insert(at, value);
            } else {
                map.remove(&at);
            }
        }
        match delta {
            Delta::Splice(changes) => changes.apply(self, forward),
            Delta::Chord(changes) => {
                for change in changes {
                    write(&mut self.chords, change, forward);
                }
            }
            Delta::Note(id, before, after) => {
                let (remove, insert) = if forward {
                    (before, after)
                } else {
                    (after, before)
                };
                let notes = &mut self.tracks.get_mut(id).expect("track in history").notes;
                if let Some(note) = remove {
                    notes.remove(&note.start);
                }
                if let Some(note) = insert {
                    notes.insert(note.start, note.clone());
                    self.next_note = self.next_note.max(note.id + 1);
                }
            }
            Delta::Notes(id, removed) => {
                let notes = &mut self.tracks.get_mut(id).expect("track in history").notes;
                if forward {
                    for note in removed.iter() {
                        notes.remove(&note.start);
                    }
                } else {
                    for note in removed.iter() {
                        notes.insert(note.start, note.clone());
                        self.next_note = self.next_note.max(note.id + 1);
                    }
                }
            }
            Delta::NoteChanges(id, changes) => {
                let notes = &mut self.tracks.get_mut(id).expect("track in history").notes;
                for (before, after) in changes.iter() {
                    let source = if forward { before } else { after };
                    notes.remove(&source.start);
                }
                for (before, after) in changes.iter() {
                    let destination = if forward { after } else { before };
                    notes.insert(destination.start, destination.clone());
                }
            }
            Delta::AddTrack(info) => {
                if forward {
                    self.next_track = self.next_track.max(info.id + 1);
                    self.tracks.insert(info.id, Track::empty(info.clone()));
                    if !self.track_order.contains(&info.id) {
                        self.track_order.push(info.id);
                    }
                } else {
                    self.take_track(info.id);
                }
            }
            Delta::DeleteTrack {
                id,
                position,
                removed,
            } => {
                if forward {
                    *removed = Some(self.take_track(*id));
                } else {
                    let track = removed.take().expect("deleted track in history");
                    self.tracks.insert(*id, track);
                    self.track_order
                        .insert((*position).min(self.track_order.len()), *id);
                }
            }
            Delta::TrackMute { id, muted } => {
                let value = if forward { *muted } else { !*muted };
                if *id == ACCOMPANIMENT {
                    self.accompaniment_muted = value;
                } else {
                    self.tracks
                        .get_mut(id)
                        .expect("track in history")
                        .info
                        .muted = value;
                }
            }
            Delta::TrackVolume { id, before, after } => {
                let volume = if forward { *after } else { *before };
                if *id == ACCOMPANIMENT {
                    self.accompaniment_volume = volume;
                } else {
                    self.tracks
                        .get_mut(id)
                        .expect("track in history")
                        .info
                        .volume = volume;
                }
            }
            Delta::TrackInfo { before, after } => {
                let info = if forward { after } else { before };
                self.tracks
                    .get_mut(&info.id)
                    .expect("track in history")
                    .info = info.clone();
            }
            Delta::TrackOrder { before, after } => {
                self.track_order = if forward {
                    after.clone()
                } else {
                    before.clone()
                };
            }
            Delta::Event(lane, changes) => {
                for change in changes {
                    write(&mut self.events[*lane], change, forward);
                }
            }
            Delta::SectionName {
                at,
                before,
                after,
                added,
            } => {
                if forward {
                    if let Some(name) = added {
                        self.section_names.push(name.clone());
                    }
                    self.events[SECTION].insert(*at, *after);
                } else {
                    if let Some(value) = before {
                        self.events[SECTION].insert(*at, *value);
                    } else {
                        self.events[SECTION].remove(at);
                    }
                    if added.is_some() {
                        self.section_names.pop();
                    }
                }
            }
            Delta::InitialMeterAndPlaceholder(meter, chord) => {
                write(&mut self.events[METER], meter, forward);
                write(&mut self.chords, chord, forward);
            }
            Delta::InitialKey {
                before,
                after,
                semitones,
            } => {
                let shift = if forward { *semitones } else { -*semitones };
                if shift != 0 {
                    for note in self
                        .tracks
                        .values_mut()
                        .flat_map(|track| track.notes.values_mut())
                    {
                        note.pitch = (i16::from(note.pitch) + shift) as u8;
                    }
                }
                let next_key = if forward { *after } else { *before };
                let bass_shift =
                    ((next_key % 12) as i16 - (self.initial_key % 12) as i16).rem_euclid(12) as u8;
                if bass_shift != 0 {
                    for slot in self.chords.values_mut() {
                        if let Some(bass) = slot.bass {
                            let pitch = (bass_pitch(bass) + bass_shift) % 12;
                            slot.bass = Some(pitch * 2 + bass % 2);
                        }
                    }
                }
                self.initial_key = next_key;
                self.rebuild_keys(0);
            }
            Delta::Modulation(changes) => {
                for change in changes.iter() {
                    write(&mut self.modulations, change, forward);
                }
                self.rebuild_keys(changes.iter().map(|change| change.0).min().unwrap());
            }
            Delta::InitialTempo { before, after } => {
                self.initial_tempo = if forward { *after } else { *before }
            }
            Delta::Tempo(changes) => {
                for change in changes {
                    write(&mut self.tempo_changes, change, forward);
                }
            }
        }
    }

    fn validate_chord_grid(&self) -> Result<(), String> {
        let (&last, slot) = self.chords.last_key_value().expect("initial chord");
        let end = last + slot.tail;
        if end > LIMIT {
            return Err("Chord duration exceeds the timeline.".into());
        }
        if slot.tail_offset != 0 {
            return Err("The final chord must end on the outline boundary.".into());
        }
        let mut previous_end = 0;
        let mut chords = self.chords.iter().peekable();
        while let Some((&at, slot)) = chords.next() {
            let nominal_end = chords.peek().map_or(end, |(&next, _)| next);
            let sounding_end = slot.sounding_end(nominal_end);
            if sounding_end <= previous_end || sounding_end > i64::from(LIMIT) {
                return Err(format!("Chord at sixteenth {at} needs a positive sounding duration within the timeline."));
            }
            previous_end = sounding_end;
        }
        for at in self.chords.keys().copied().chain([end]) {
            if !timeline::is_beat_boundary(&self.events, at) {
                return Err(format!(
                    "Chord boundaries must be on beats. Check sixteenth {at}."
                ));
            }
        }
        if self.tracks.values().any(|track| {
            track
                .notes
                .last_key_value()
                .is_some_and(|(_, note)| i64::from(note.end) > previous_end)
        }) {
            return Err(NOTE_OUTSIDE_OUTLINE.into());
        }
        Ok(())
    }

    fn apply_checked(&mut self, delta: &mut Delta, forward: bool) -> Result<(), String> {
        self.apply(delta, forward);
        if matches!(delta, Delta::Splice(_)) {
            if let Err(error) = self.validate_structure() {
                self.apply(delta, !forward);
                self.rebuild_keys(0);
                self.rebuild_tempos(0)
                    .expect("previous tempo map was valid");
                return Err(error);
            }
        }
        if matches!(
            delta,
            Delta::Chord(_) | Delta::Event(METER, _) | Delta::InitialMeterAndPlaceholder(..)
        ) {
            if let Err(error) = self.validate_chord_grid() {
                self.apply(delta, !forward);
                return Err(error);
            }
        }
        if let Some(from) = delta.tempo_start() {
            if let Err(error) = self.rebuild_tempos(from) {
                self.apply(delta, !forward);
                return Err(error);
            }
        }
        self.sync_anchors(delta);
        Ok(())
    }

    fn initial_key_shift(&self, value: u16, follow: TransposeDirection) -> Result<i16, String> {
        let up = ((value % 12) as i16 - (self.initial_key % 12) as i16).rem_euclid(12);
        if up == 0 {
            return Ok(0);
        }
        let down = up - 12;
        let (min, max) = self
            .tracks
            .values()
            .flat_map(|track| track.notes.values())
            .fold((127, 0), |(min, max), note| {
                (
                    min.min(i16::from(note.pitch)),
                    max.max(i16::from(note.pitch)),
                )
            });
        let fits = |shift| min + shift >= 0 && max + shift <= 127;
        let nearest = if up <= -down { [up, down] } else { [down, up] };
        let directions = match follow {
            TransposeDirection::Nearest => &nearest[..],
            TransposeDirection::Up => std::slice::from_ref(&up),
            TransposeDirection::Down => std::slice::from_ref(&down),
        };
        directions
            .iter()
            .copied()
            .find(|shift| fits(*shift))
            .ok_or_else(|| {
                "Transposition would move notes outside the MIDI pitch range (0–127).".into()
            })
    }

    #[cfg(test)]
    pub(crate) fn edit(&mut self, edit: Edit) -> Result<(), String> {
        self.edit_on_track(edit, FIRST_TRACK).map(drop)
    }

    pub fn edit_on_track(
        &mut self,
        edit: Edit,
        track_id: TrackId,
    ) -> Result<Option<Transposition>, String> {
        let delta = match edit {
            Edit::Undo => {
                if let Some(mut delta) = self.undo.pop() {
                    self.apply_checked(&mut delta, false)
                        .expect("undo restores a validated state");
                    self.redo.push(delta);
                }
                return Ok(None);
            }
            Edit::Redo => {
                if let Some(mut delta) = self.redo.pop() {
                    self.apply_checked(&mut delta, true)
                        .expect("redo restores a validated state");
                    self.undo.push(delta);
                }
                return Ok(None);
            }
            Edit::InsertChord {
                at,
                length,
                allow_removal,
            } => self.splice_chord(at, length, allow_removal)?,
            Edit::DeleteChord {
                at,
                keep_modulation,
                allow_removal,
            } => self.delete_chord_interval(at, keep_modulation, allow_removal)?,
            Edit::DeleteChordRange {
                first,
                last,
                allow_removal,
            } => self.delete_chord_range(first, last, allow_removal)?,
            Edit::SplitChord { at, boundary } => {
                let slot = self.slot(at)?;
                let end = self.next(at).map_or(at + slot.tail, |(next, _)| next);
                if boundary <= at || boundary >= end {
                    return Err("Choose a beat inside the chord block.".into());
                }
                // The previous slot owns the incoming offset. Move only the outgoing offset.
                let left = Slot {
                    tail: boundary - at,
                    tail_offset: 0,
                    ..slot
                };
                let right = Slot {
                    tail: end - boundary,
                    ..slot
                };
                Delta::Chord(vec![
                    (at, Some(slot), Some(left)),
                    (boundary, None, Some(right)),
                ])
            }
            Edit::MergeChords { left, right } => {
                let left_slot = self.slot(left)?;
                let (next, right_slot) = self.next(left).ok_or("Select two adjacent blocks.")?;
                if right != next {
                    return Err("Select two adjacent blocks.".into());
                }
                if self.has_chord_boundary_event(right) {
                    return Err(
                        "Move or remove the timeline events at the shared boundary before merging."
                            .into(),
                    );
                }
                let end = self
                    .next(right)
                    .map_or(right + right_slot.tail, |(next, _)| next);
                let merged = Slot {
                    tail: end - left,
                    tail_offset: right_slot.tail_offset,
                    ..left_slot
                };
                Delta::Chord(vec![
                    (left, Some(left_slot), Some(merged)),
                    (right, Some(right_slot), None),
                ])
            }
            Edit::SetDegree { at, index, seventh } => {
                let mut slot = self.slot(at)?;
                let minor = self.key_at(at).1 >= 12;
                let table = match (minor, seventh) {
                    (false, false) => MAJOR_TRIADS,
                    (false, true) => SEVENTHS,
                    (true, false) => MINOR_TRIADS,
                    (true, true) => MINOR_SEVENTHS,
                };
                let symbol = *table.get(index).ok_or("Invalid degree.")?;
                let accidental = if minor {
                    (i16::from(MINOR_SCALE[index]) - i16::from(SCALE[index])) as i8
                } else {
                    0
                };
                let degree = Degree {
                    index,
                    accidental,
                    symbol,
                };
                if slot.degree != Some(degree) {
                    slot.bass = None;
                }
                slot.degree = Some(degree);
                self.chord_edit(at, slot)
            }
            Edit::ChangeRoot { at, direction } => {
                let Some(delta) = self.change_root(at, direction)? else {
                    return Ok(None);
                };
                delta
            }
            Edit::ChangeSymbol { at, direction } => {
                let mut slot = self.slot(at)?;
                let old = slot.degree.ok_or("Select a chord first.")?;
                let Some(symbol) = old.related().get(direction).copied().flatten() else {
                    return Ok(None);
                };
                slot.degree = Some(Degree { symbol, ..old });
                slot.bass = None;
                self.chord_edit(at, slot)
            }
            Edit::SetEvent { at, lane, value } => {
                if at >= LIMIT || !timeline::valid(lane, value) {
                    return Err("Invalid timeline event.".into());
                }
                if lane == SECTION && !self.chords.contains_key(&at) {
                    return Err("Place sections at a block start.".into());
                }
                let change = (at, self.events[lane].get(&at).copied(), Some(value));
                let initial_slot = self.slot(0)?;
                let initial_meter = timeline::value(&self.events, METER, 0);
                if lane == METER
                    && at == 0
                    && self.chords.len() == 1
                    && self.all_notes().next().is_none()
                    && initial_slot.degree.is_none()
                    && initial_slot.tail_offset == 0
                    && initial_slot.tail == timeline::measure_length(initial_meter)
                {
                    Delta::InitialMeterAndPlaceholder(
                        change,
                        (
                            0,
                            Some(initial_slot),
                            Some(Slot::new(timeline::measure_length(value))),
                        ),
                    )
                } else {
                    Delta::Event(lane, vec![change])
                }
            }
            Edit::SetSectionName { at, name } => {
                if !self.chords.contains_key(&at)
                    || (at != 0 && !self.events[SECTION].contains_key(&at))
                {
                    return Err("Select a section first.".into());
                }
                let name = name.trim().to_owned();
                if !Self::valid_section_name(&name) {
                    return Err("Enter a nonempty ASCII section name.".into());
                }
                let before = self.events[SECTION].get(&at).copied();
                let current = before.unwrap_or(timeline::DEFAULTS[SECTION]);
                if self.section_names[usize::from(current)] == name {
                    return Ok(None);
                }
                let (after, added) = match self.section_names.iter().position(|item| item == &name)
                {
                    Some(index) => (index as u16, None),
                    None => (
                        u16::try_from(self.section_names.len())
                            .map_err(|_| "Too many section names.")?,
                        Some(name),
                    ),
                };
                Delta::SectionName {
                    at,
                    before,
                    after,
                    added,
                }
            }
            Edit::SetInitialKey { value } => {
                if value >= 24 {
                    return Err("Invalid initial key.".into());
                }
                if value == self.initial_key {
                    return Ok(None);
                }
                Delta::InitialKey {
                    before: self.initial_key,
                    after: value,
                    semitones: 0,
                }
            }
            Edit::SetInitialKeyFollowing { value, follow } => {
                if value >= 24 {
                    return Err("Invalid initial key.".into());
                }
                if value == self.initial_key {
                    return Ok(None);
                }
                Delta::InitialKey {
                    before: self.initial_key,
                    after: value,
                    semitones: self.initial_key_shift(value, follow)?,
                }
            }
            Edit::SetModulation { at, modulation } => {
                if at == 0 || at >= LIMIT || !modulation.valid() {
                    return Err("Invalid relative modulation.".into());
                }
                if !self.chords.contains_key(&at) {
                    return Err("Modulation must start on a block. Adjust block lengths or insert a block in Outline.".into());
                }
                Delta::Modulation(vec![(
                    at,
                    self.modulations.get(&at).copied(),
                    Some(modulation),
                )])
            }
            Edit::SetInitialTempo { value } => {
                timeline::checked_bpm(i32::from(value))?;
                if value == self.initial_tempo {
                    return Ok(None);
                }
                Delta::InitialTempo {
                    before: self.initial_tempo,
                    after: value,
                }
            }
            Edit::SetTempoChange { at, change } => {
                if at == 0 || at >= LIMIT {
                    return Err("Place tempo changes after the start.".into());
                }
                if !self.chords.contains_key(&at) {
                    return Err("Place tempo changes at a block start.".into());
                }
                Delta::Tempo(vec![(
                    at,
                    self.tempo_changes.get(&at).copied(),
                    Some(change),
                )])
            }
            Edit::MoveEvent {
                at,
                lane: TEMPO,
                to,
            } => {
                let change = *self
                    .tempo_changes
                    .get(&at)
                    .ok_or("Select a tempo change first.")?;
                if at == to {
                    return Ok(None);
                }
                if to == 0 || to >= LIMIT || self.tempo_changes.contains_key(&to) {
                    return Err("Choose an empty tempo position after the start.".into());
                }
                if !self.chords.contains_key(&to) {
                    return Err("Move the tempo change to a block start.".into());
                }
                Delta::Tempo(vec![(at, Some(change), None), (to, None, Some(change))])
            }
            Edit::DeleteEvent { at, lane: TEMPO } => {
                let change = *self
                    .tempo_changes
                    .get(&at)
                    .ok_or("Select a tempo change first.")?;
                Delta::Tempo(vec![(at, Some(change), None)])
            }
            Edit::MoveEvent { at, lane: KEY, to } => {
                let change = *self
                    .modulations
                    .get(&at)
                    .ok_or("Select a modulation first.")?;
                if at == to {
                    return Ok(None);
                }
                if to == 0 || to >= LIMIT || self.modulations.contains_key(&to) {
                    return Err("Choose an empty modulation position after the start.".into());
                }
                if !self.chords.contains_key(&to) {
                    return Err("Move the modulation to a chord boundary.".into());
                }
                Delta::Modulation(vec![(at, Some(change), None), (to, None, Some(change))])
            }
            Edit::DeleteEvent { at, lane: KEY } => {
                let change = *self
                    .modulations
                    .get(&at)
                    .ok_or("Select a modulation first.")?;
                Delta::Modulation(vec![(at, Some(change), None)])
            }
            Edit::MoveEvent { at, lane, to } => {
                if lane == SECTION {
                    if at == 0 {
                        return Err("The first section cannot be moved.".into());
                    }
                    let previous = self.events[SECTION]
                        .range(..at)
                        .next_back()
                        .map_or(0, |(&at, _)| at);
                    let next = self.events[SECTION]
                        .range((std::ops::Bound::Excluded(at), std::ops::Bound::Unbounded))
                        .next()
                        .map_or(self.harmony_end(), |(&at, _)| at);
                    if to <= previous || to >= next || !self.chords.contains_key(&to) {
                        return Err(
                            "Move the section to a block start between its neighboring sections."
                                .into(),
                        );
                    }
                }
                let map = self.events.get(lane).ok_or("Invalid event lane.")?;
                let value = *map.get(&at).ok_or("Select an event first.")?;
                if at == to {
                    return Ok(None);
                }
                if to >= LIMIT || map.contains_key(&to) {
                    return Err("Choose an empty event position.".into());
                }
                Delta::Event(lane, vec![(at, Some(value), None), (to, None, Some(value))])
            }
            Edit::DeleteEvent { at, lane } => {
                if at == 0 && matches!(lane, SECTION | METER) {
                    return Err("The initial section or meter cannot be deleted.".into());
                }
                let value = self
                    .events
                    .get(lane)
                    .and_then(|map| map.get(&at))
                    .copied()
                    .ok_or("Select an event first.")?;
                Delta::Event(lane, vec![(at, Some(value), None)])
            }
            Edit::ResizeChord {
                at,
                delta,
                allow_removal,
            } => self.resize_chord_interval(at, delta, allow_removal)?,
            Edit::OffsetChordTail { at, delta } => {
                let mut slot = self.slot(at)?;
                if self.next(at).is_none() {
                    return Ok(None);
                }
                let offset = i16::from(slot.tail_offset) + i16::from(delta);
                let limit = i16::from(CHORD_TAIL_LIMIT);
                if !(-limit..=limit).contains(&offset) || offset == i16::from(slot.tail_offset) {
                    return Ok(None);
                }
                slot.tail_offset = offset as i8;
                self.chord_edit(at, slot)
            }
            Edit::SetBass { at, index } => {
                let mut slot = self.slot(at)?;
                let degree = slot.degree.ok_or("Select a chord first.")?;
                if let Some(index) = index {
                    if index >= 24 || bass_pitch(index) == self.degree_root(at, degree) {
                        return Err(
                            "The bass must be a different pitch from the chord root.".into()
                        );
                    }
                }
                if slot.bass == index {
                    return Ok(None);
                }
                slot.bass = index;
                self.chord_edit(at, slot)
            }
            Edit::InsertNote { at, length, pitch } => {
                let end = at.checked_add(length).ok_or("Invalid note duration.")?;
                if self.next_note == u32::MAX {
                    return Err("No more note IDs are available.".into());
                }
                let note = Note {
                    id: self.next_note,
                    start: at,
                    end,
                    pitch,
                    pron: None,
                };
                self.validate_note(track_id, &note)?;
                Delta::Note(track_id, None, Some(note))
            }
            Edit::DeleteNote { at, id } => {
                let old = self.selected_note(track_id, at, id)?;
                Delta::Note(track_id, Some(old), None)
            }
            Edit::DeleteNoteRange { from, to } => {
                if from.at >= to.at {
                    return Err("Select at least two notes for range deletion.".into());
                }
                let first = self.selected_note(track_id, from.at, from.id)?;
                let last = self.selected_note(track_id, to.at, to.id)?;
                let removed = self.tracks[&track_id]
                    .notes
                    .range(first.start..=last.start)
                    .map(|(_, note)| note.clone())
                    .collect::<Vec<_>>();
                if removed.len() < 2 || removed.last().is_none_or(|note| note.id != last.id) {
                    return Err("The selected note range is no longer valid.".into());
                }
                Delta::Notes(track_id, removed)
            }
            Edit::MoveNotePitch {
                from,
                to,
                direction,
                constraint,
            } => {
                if !matches!(direction, -1 | 1) || from.at > to.at {
                    return Err("Invalid pitch movement range.".into());
                }
                let first = self.selected_note(track_id, from.at, from.id)?;
                let last = self.selected_note(track_id, to.at, to.id)?;
                let notes = self.tracks[&track_id]
                    .notes
                    .range(first.start..=last.start)
                    .map(|(_, note)| note.clone())
                    .collect::<Vec<_>>();
                if notes.is_empty() || notes.last().is_none_or(|note| note.id != last.id) {
                    return Err("The selected note range is no longer valid.".into());
                }
                let changes = notes
                    .into_iter()
                    .map(|before| {
                        let mut after = before.clone();
                        after.pitch = match constraint {
                            PitchConstraint::Scale => {
                                let key = self.key_at(before.start).1;
                                next_matching_pitch(before.pitch, direction, |pitch| {
                                    pitch_is_in_scale(pitch, key)
                                })
                            }
                            PitchConstraint::Chord => {
                                let tones = self.sounding_chord_pitch_classes(before.start);
                                if tones == 0 {
                                    before.pitch
                                } else {
                                    next_matching_pitch(before.pitch, direction, |pitch| {
                                        pitch_class_matches(pitch, tones)
                                    })
                                }
                            }
                        };
                        (before, after)
                    })
                    .filter(|(before, after)| before.pitch != after.pitch)
                    .collect::<Vec<_>>();
                if changes.is_empty() {
                    return Ok(None);
                }
                Delta::NoteChanges(track_id, changes)
            }
            Edit::MoveNoteRange { from, to, delta } => {
                if from.at >= to.at {
                    return Err("Select at least two notes to move together.".into());
                }
                let first = self.selected_note(track_id, from.at, from.id)?;
                let last = self.selected_note(track_id, to.at, to.id)?;
                if delta == 0 {
                    return Ok(None);
                }
                let start = first
                    .start
                    .checked_add_signed(delta)
                    .ok_or(NOTE_OUTSIDE_OUTLINE)?;
                let end = last
                    .end
                    .checked_add_signed(delta)
                    .ok_or(NOTE_OUTSIDE_OUTLINE)?;
                if end > self.harmony_end() {
                    return Err(NOTE_OUTSIDE_OUTLINE.into());
                }
                let notes = &self.tracks[&track_id].notes;
                let previous = notes.range(..first.start).next_back();
                let next = notes.range(last.start + 1..).next();
                if previous.is_some_and(|(_, note)| note.end > start)
                    || next.is_some_and(|(_, note)| note.start < end)
                {
                    return Err("The selected notes cannot move past neighboring notes.".into());
                }
                let changes = notes
                    .range(first.start..=last.start)
                    .map(|(_, before)| {
                        let mut after = before.clone();
                        after.start = before.start - first.start + start;
                        after.end = before.end - first.start + start;
                        (before.clone(), after)
                    })
                    .collect();
                Delta::NoteChanges(track_id, changes)
            }
            Edit::UpdateNote {
                at,
                id,
                start,
                end,
                pitch,
            } => {
                let old = self.selected_note(track_id, at, id)?;
                let note = Note {
                    id,
                    start,
                    end,
                    pitch,
                    pron: old.pron.clone(),
                };
                if note == old {
                    return Ok(None);
                }
                self.validate_note(track_id, &note)?;
                Delta::Note(track_id, Some(old), Some(note))
            }
            Edit::SetNotePron { at, id, pron } => {
                let old = self.selected_note(track_id, at, id)?;
                let pron = pron.as_deref().map(pronunciation::validate).transpose()?;
                if old.pron == pron {
                    return Ok(None);
                }
                let mut note = old.clone();
                note.pron = pron;
                Delta::Note(track_id, Some(old), Some(note))
            }
            Edit::AddMidiTrack {
                name,
                method,
                instrument,
            } => self.add_midi_track(name, method, instrument)?,
            Edit::RenameTrack { name, new_name } => {
                let Some(delta) = self.rename_track(name, new_name)? else {
                    return Ok(None);
                };
                delta
            }
            Edit::SetTrackInstrument { name, instrument } => {
                let Some(delta) = self.set_track_instrument(name, instrument)? else {
                    return Ok(None);
                };
                delta
            }
            Edit::ToggleTrackMute { id } => self.toggle_track_mute(id)?,
            Edit::AdjustTrackVolume { id, direction } => {
                let Some(delta) = self.adjust_track_volume(id, direction)? else {
                    return Ok(None);
                };
                delta
            }
            Edit::ToggleTrackSolo { id } => return self.toggle_track_solo(id).map(|()| None),
            Edit::MoveTrack { id, direction } => {
                let Some(delta) = self.move_track(id, direction)? else {
                    return Ok(None);
                };
                delta
            }
            Edit::DeleteTrack { id } => self.delete_track(id)?,
        };
        let mut delta = match delta {
            Delta::Event(METER, changes) => self.remeter(changes)?,
            other => other,
        };
        self.apply_checked(&mut delta, true)?;
        let transposition = match &delta {
            Delta::InitialKey { semitones, .. } if *semitones != 0 => {
                let tracks: Vec<_> = self
                    .track_order
                    .iter()
                    .filter_map(|id| {
                        let track = &self.tracks[id];
                        (!track.notes.is_empty()).then(|| track.info.name.clone())
                    })
                    .collect();
                (!tracks.is_empty()).then_some(Transposition {
                    semitones: *semitones,
                    tracks,
                })
            }
            _ => None,
        };
        self.undo.push(delta);
        self.redo.clear();
        Ok(transposition)
    }

    fn validate_note(&self, track_id: TrackId, note: &Note) -> Result<(), String> {
        let track = self
            .tracks
            .get(&track_id)
            .ok_or("Select an editable track first.")?;
        if note.end <= note.start || note.end > LIMIT {
            return Err("The note needs a positive duration within the timeline.".into());
        }
        if note.end > self.harmony_end() {
            return Err(NOTE_OUTSIDE_OUTLINE.into());
        }
        if note.pitch > 127 {
            return Err("Pitch is out of range.".into());
        }
        if track
            .notes
            .range(..note.end)
            .rev()
            .map(|(_, candidate)| candidate)
            .find(|candidate| candidate.id != note.id)
            .is_some_and(|previous| previous.end > note.start)
        {
            return Err("Melody notes cannot overlap.".into());
        }
        Ok(())
    }

    fn selected_note(&self, track_id: TrackId, at: u32, id: u32) -> Result<Note, String> {
        self.note_at(track_id, at)
            .filter(|note| note.id == id)
            .ok_or_else(|| "Select a melody note first.".into())
    }

    pub(crate) fn note_at(&self, track_id: TrackId, at: u32) -> Option<Note> {
        self.tracks
            .get(&track_id)
            .and_then(|track| track.notes.get(&at))
            .cloned()
    }

    fn preview_accompaniment(&self, from: u32) -> (Vec<PlaybackNote>, Vec<PlaybackNote>) {
        if self.accompaniment_muted || self.solo_track.is_some() {
            return (Vec::new(), Vec::new());
        }
        let mut keys = Vec::new();
        let mut bass = Vec::new();
        let first = self
            .chords
            .range(..=from.saturating_sub(8))
            .next_back()
            .map_or(0, |(&at, _)| at);
        let mut chords = self.chords.range(first..).peekable();
        let mut sounding_start = self.chord_sounding_start(first);
        while let Some((&at, slot)) = chords.next() {
            let nominal_end = chords.peek().map_or(at + slot.tail, |(&next, _)| next);
            let boundary = slot.sounding_end(nominal_end) as u32;
            let start = sounding_start.max(from);
            sounding_start = boundary;
            if boundary <= from {
                continue;
            }
            let Some(degree) = slot.degree else { continue };
            let root = self.degree_root(at, degree);
            let tones = crate::music::intervals(degree.symbol).expect("validated chord symbol");
            let bass_pitch = slot.bass.map_or(root, bass_pitch);
            let bass_offset = (bass_pitch + 12 - root) % 12;
            let inversion = slot.bass.is_some()
                && bass_offset != 0
                && tones.iter().any(|tone| tone % 12 == bass_offset);
            for &tone in tones {
                if inversion && tone % 12 == bass_offset {
                    continue;
                }
                let voicing = if inversion && tone < bass_offset {
                    tone + 12
                } else {
                    tone
                };
                keys.push(PlaybackNote {
                    start,
                    end: boundary,
                    pitch: 48 + root + voicing,
                });
            }
            bass.push(PlaybackNote {
                start,
                end: boundary,
                pitch: 36 + bass_pitch,
            });
        }
        (keys, bass)
    }

    #[cfg(test)]
    pub fn preview(&self) -> Preview {
        self.preview_from(0)
    }

    pub fn preview_from(&self, start: u32) -> Preview {
        let (keys, bass) = self.preview_accompaniment(start);
        Preview {
            accompaniment_volume: self.accompaniment_volume,
            tracks: self
                .track_order
                .iter()
                .filter_map(|id| self.tracks.get(id))
                .filter(|track| {
                    !track.info.muted && self.solo_track.is_none_or(|solo| solo == track.info.id)
                })
                .filter_map(|track| {
                    let first = track
                        .notes
                        .range(..start)
                        .next_back()
                        .filter(|(_, note)| note.end > start)
                        .map_or(start, |(&at, _)| at);
                    Some(TrackPreview {
                        instrument: track.info.instrument.clone()?,
                        volume: track.info.volume,
                        notes: track
                            .notes
                            .range(first..)
                            .map(|(_, note)| note.playback_from(start))
                            .collect(),
                    })
                })
                .collect(),
            keys,
            bass,
            tempos: std::iter::once((start, self.tempo_at(start).1))
                .chain(
                    self.resolved_tempos
                        .range((std::ops::Bound::Excluded(start), std::ops::Bound::Unbounded))
                        .map(|(&at, &value)| (at, value)),
                )
                .collect(),
            start,
            end: self.end(),
        }
    }
}

fn scale_degree_label(pitch: u8, key: u16) -> &'static str {
    const LABELS: [&str; 12] = [
        "1", "#1", "2", "#2", "3", "4", "#4", "5", "#5", "6", "#6", "7",
    ];
    let interval = (pitch + 12 - (key % 12) as u8) % 12;
    LABELS[usize::from(interval)]
}

fn pitch_is_in_scale(pitch: u8, key: u16) -> bool {
    let scale = if key < 12 { &SCALE } else { &MINOR_SCALE };
    scale.contains(&((pitch + 12 - (key % 12) as u8) % 12))
}

fn pitch_class_matches(pitch: u8, pitch_classes: u16) -> bool {
    pitch_classes & (1 << (pitch % 12)) != 0
}

fn next_matching_pitch(pitch: u8, direction: i8, matches: impl Fn(u8) -> bool) -> u8 {
    let mut next = i16::from(pitch);
    loop {
        next += i16::from(direction);
        if !(0..=127).contains(&next) {
            return pitch;
        }
        if matches(next as u8) {
            return next as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bass_selection_validates_inverts_and_clears_on_chord_changes() {
        use super::*;
        let mut editor = Editor::default();
        assert!(editor
            .edit(Edit::SetBass {
                at: 0,
                index: Some(8)
            })
            .is_err());
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            })
            .unwrap();
        assert!(editor
            .edit(Edit::SetBass {
                at: 0,
                index: Some(0)
            })
            .is_err());
        assert!(editor
            .edit(Edit::SetBass {
                at: 0,
                index: Some(24)
            })
            .is_err());
        editor
            .edit(Edit::SetBass {
                at: 0,
                index: Some(8),
            })
            .unwrap();
        let preview = editor.preview();
        assert_eq!(preview.bass[0].pitch, 40);
        let mut keys = preview
            .keys
            .iter()
            .map(|note| note.pitch)
            .collect::<Vec<_>>();
        keys.sort();
        assert_eq!(keys, [55, 60]);
        editor
            .edit(Edit::ChangeRoot {
                at: 0,
                direction: 1,
            })
            .unwrap();
        assert_eq!(editor.view(0, 16, 0).unwrap().chords[0].bass, None);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.view(0, 16, 0).unwrap().chords[0].bass, Some(8));
        editor
            .edit(Edit::ChangeSymbol {
                at: 0,
                direction: 3,
            })
            .unwrap();
        assert_eq!(editor.view(0, 16, 0).unwrap().chords[0].bass, None);
        editor.edit(Edit::Undo).unwrap();
        editor.edit(Edit::SetBass { at: 0, index: None }).unwrap();
        assert_eq!(editor.view(0, 16, 0).unwrap().chords[0].bass, None);
    }

    #[test]
    fn bass_choices_include_chromatic_notes_and_keep_enharmonic_spelling() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            })
            .unwrap();
        let choices = editor.view(0, 16, 0).unwrap().chords.remove(0).bass_choices;
        assert_eq!(choices.len(), 12);
        let c_sharp = &choices[1];
        assert_eq!(c_sharp.pitch_name, "D♭");
        assert_eq!(c_sharp.alternate_pitch_name, Some("C♯"));
        editor
            .edit(Edit::SetBass {
                at: 0,
                index: c_sharp.alternate_index,
            })
            .unwrap();
        let view = editor.view(0, 16, 0).unwrap();
        assert_eq!(view.chords[0].resolved, "C/C♯");
        assert_eq!(view.chords[0].label, "Ⅰ/#Ⅰ");
        editor
            .edit(Edit::SetBass {
                at: 0,
                index: Some(c_sharp.index),
            })
            .unwrap();
        let view = editor.view(0, 16, 0).unwrap();
        assert_eq!(view.chords[0].resolved, "C/D♭");
        assert_eq!(view.chords[0].label, "Ⅰ/♭Ⅱ");
    }

    #[test]
    fn natural_bass_notes_prefer_their_unaltered_scale_degree() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetBass {
                at: 0,
                index: Some(22),
            })
            .unwrap();
        let chord = &editor.view(0, 16, 0).unwrap().chords[0];
        assert_eq!(chord.label, "Ⅰ/Ⅶ");
        assert_eq!(chord.resolved, "C/B");
    }

    #[test]
    fn initial_scale_changes_transpose_on_chord_basses_with_undo() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 2,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetBass {
                at: 0,
                index: Some(12),
            })
            .unwrap();
        let before = editor.view(0, 16, 0).unwrap().chords.remove(0);
        assert_eq!(before.label, "Ⅲm/♭Ⅴ");
        assert_eq!(before.resolved, "Em/G♭");

        editor.edit(Edit::SetInitialKey { value: 2 }).unwrap();
        let after = editor.view(0, 16, 0).unwrap().chords.remove(0);
        assert_eq!(after.label, "Ⅲm/♭Ⅴ");
        assert_eq!(after.resolved, "G♭m/A♭");

        editor.edit(Edit::Undo).unwrap();
        let restored = editor.view(0, 16, 0).unwrap().chords.remove(0);
        assert_eq!(restored.label, before.label);
        assert_eq!(restored.resolved, before.resolved);
    }
    #[test]
    fn outline_jumps_search_all_blocks_and_skip_events_in_the_current_block() {
        use super::*;
        let mut editor = Editor::default();
        for at in [16, 32, 48, 64] {
            editor
                .edit(Edit::InsertChord {
                    at,
                    length: Some(16),
                    allow_removal: false,
                })
                .unwrap();
        }
        for at in [16, 48] {
            editor
                .edit(Edit::SetEvent {
                    at,
                    lane: SECTION,
                    value: 1,
                })
                .unwrap();
        }
        editor
            .edit(Edit::SetTempoChange {
                at: 32,
                change: TempoChange::Addition { amount: 5 },
            })
            .unwrap();
        editor
            .edit(Edit::SetModulation {
                at: 48,
                modulation: Modulation::Fifths { amount: 1 },
            })
            .unwrap();
        let middle = editor.view(0, 16, 32).unwrap().block_jumps;
        assert_eq!((middle.previous_section, middle.next_section), (16, 48));
        assert_eq!((middle.previous_event, middle.next_event), (16, 48));
        let later = editor.view(0, 16, 48).unwrap().block_jumps;
        assert_eq!((later.previous_section, later.next_section), (16, 64));
        assert_eq!((later.previous_event, later.next_event), (32, 64));
        let first = editor.view(0, 16, 0).unwrap().block_jumps;
        assert_eq!(first.previous_event, 0);
        assert_eq!(first.next_event, 16);
    }
    #[test]
    fn viewport_key_regions_include_the_key_before_the_visible_range() {
        use super::*;
        let mut editor = Editor::default();
        for at in [16, 32] {
            editor
                .edit(Edit::InsertChord {
                    at,
                    length: Some(16),
                    allow_removal: false,
                })
                .unwrap();
        }
        editor
            .edit(Edit::SetModulation {
                at: 16,
                modulation: Modulation::Fifths { amount: 1 },
            })
            .unwrap();
        editor
            .edit(Edit::SetModulation {
                at: 32,
                modulation: Modulation::Relative,
            })
            .unwrap();
        assert_eq!(
            editor.view(8, 40, 20).unwrap().key_regions,
            [(0, 0), (16, 7), (32, 16)]
        );
        assert_eq!(
            editor.view(16, 32, 20).unwrap().key_regions,
            [(16, 7), (32, 16)]
        );
        assert_eq!(editor.view(20, 28, 20).unwrap().key_regions, [(16, 7)]);
    }
    #[test]
    fn initial_key_follow_moves_all_tracks_and_undoes_as_one_edit() {
        use super::*;

        let mut editor = Editor::default();
        editor
            .edit(Edit::AddMidiTrack {
                name: "lead".into(),
                method: MidiMethod::Vocal,
                instrument: None,
            })
            .unwrap();
        let second = editor.track_order[1];
        for id in [FIRST_TRACK, second] {
            editor
                .edit_on_track(
                    Edit::InsertNote {
                        at: 0,
                        length: 4,
                        pitch: 60,
                    },
                    id,
                )
                .unwrap();
        }
        let pitches =
            |editor: &Editor| [FIRST_TRACK, second].map(|id| editor.note_at(id, 0).unwrap().pitch);
        let edit =
            serde_json::from_str(r#"{"kind":"setInitialKeyFollowing","value":2,"follow":"down"}"#)
                .unwrap();
        let report = editor.edit_on_track(edit, FIRST_TRACK).unwrap().unwrap();
        assert_eq!(report.semitones, -10);
        assert_eq!(report.tracks.len(), 2);
        assert_eq!(report.tracks[1], "lead");
        assert_eq!((editor.initial_key, pitches(&editor)), (2, [50, 50]));
        editor.edit(Edit::Undo).unwrap();
        assert_eq!((editor.initial_key, pitches(&editor)), (0, [60, 60]));
        editor.edit(Edit::Redo).unwrap();
        assert_eq!((editor.initial_key, pitches(&editor)), (2, [50, 50]));
        editor.edit(Edit::Undo).unwrap();
        let report = editor
            .edit_on_track(
                Edit::SetInitialKeyFollowing {
                    value: 2,
                    follow: TransposeDirection::Nearest,
                },
                FIRST_TRACK,
            )
            .unwrap()
            .unwrap();
        assert_eq!(report.semitones, 2);
        assert_eq!((editor.initial_key, pitches(&editor)), (2, [62, 62]));
    }

    #[test]
    fn initial_key_follow_respects_pitch_limits_before_changing_anything() {
        use super::*;

        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertNote {
                at: 0,
                length: 4,
                pitch: 127,
            })
            .unwrap();
        let edit = |follow| Edit::SetInitialKeyFollowing { value: 2, follow };
        let history = editor.undo.len();
        assert!(editor
            .edit(edit(TransposeDirection::Up))
            .unwrap_err()
            .contains("MIDI pitch range"));
        assert_eq!(editor.initial_key, 0);
        assert_eq!(editor.undo.len(), history);
        assert_eq!(editor.note_at(FIRST_TRACK, 0).unwrap().pitch, 127);

        editor.edit(edit(TransposeDirection::Nearest)).unwrap();
        assert_eq!(editor.initial_key, 2);
        assert_eq!(editor.note_at(FIRST_TRACK, 0).unwrap().pitch, 117);
        editor.edit(Edit::Undo).unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 4,
                length: 4,
                pitch: 0,
            })
            .unwrap();
        assert!(editor.edit(edit(TransposeDirection::Nearest)).is_err());
        assert_eq!(editor.initial_key, 0);
        assert_eq!(editor.note_at(FIRST_TRACK, 4).unwrap().pitch, 0);
    }
    use super::*;

    #[test]
    fn chord_borrowing_checks_all_tones_against_the_local_scale() {
        let mut editor = Editor::default();
        assert!(!editor.view(0, 16, 0).unwrap().chords[0].borrowed);
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: true,
            })
            .unwrap();
        assert!(!editor.view(0, 16, 0).unwrap().chords[0].borrowed);
        editor
            .edit(Edit::ChangeSymbol {
                at: 0,
                direction: 2,
            })
            .unwrap();
        editor
            .edit(Edit::ChangeSymbol {
                at: 0,
                direction: 3,
            })
            .unwrap();
        assert!(editor.view(0, 16, 0).unwrap().chords[0].borrowed);
        editor
            .edit(Edit::ChangeSymbol {
                at: 0,
                direction: 2,
            })
            .unwrap();
        assert!(!editor.view(0, 16, 0).unwrap().chords[0].borrowed);
        editor.edit(Edit::SetInitialKey { value: 12 }).unwrap();
        assert!(editor.view(0, 16, 0).unwrap().chords[0].borrowed);
        editor.edit(Edit::Undo).unwrap();
        assert!(!editor.view(0, 16, 0).unwrap().chords[0].borrowed);
    }

    #[test]
    fn root_steps_use_directional_spelling_and_preserve_chord_quality() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: true,
            })
            .unwrap();
        editor
            .edit(Edit::ChangeRoot {
                at: 0,
                direction: 1,
            })
            .unwrap();
        let view = editor.view(0, 16, 0).unwrap();
        assert_eq!(view.chords[0].label, "#ⅠM7");
        assert_eq!(view.chords[0].resolved, "C♯M7");
        assert_eq!(editor.preview().bass[0].pitch, 37);
        editor
            .edit(Edit::ChangeRoot {
                at: 0,
                direction: 1,
            })
            .unwrap();
        editor
            .edit(Edit::ChangeRoot {
                at: 0,
                direction: -1,
            })
            .unwrap();
        let view = editor.view(0, 16, 0).unwrap();
        assert_eq!(view.chords[0].label, "♭ⅡM7");
        assert_eq!(view.chords[0].resolved, "D♭M7");
        let bytes = editor.encode().unwrap();
        let restored = Editor::decode(&bytes).unwrap();
        assert_eq!(restored.encode().unwrap(), bytes);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.view(0, 16, 0).unwrap().chords[0].resolved, "DM7");
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.encode().unwrap(), bytes);
    }

    #[test]
    fn minor_root_steps_use_the_same_chromatic_spelling() {
        let mut editor = Editor::default();
        editor.edit(Edit::SetInitialKey { value: 12 }).unwrap();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 1,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::ChangeRoot {
                at: 0,
                direction: 1,
            })
            .unwrap();
        let view = editor.view(0, 16, 0).unwrap();
        assert_eq!(view.chords[0].label, "#Ⅱm-5");
        assert_eq!(view.chords[0].resolved, "D♯m-5");
    }

    #[test]
    fn melody_edits_stay_within_the_outline_even_in_no_chord_blocks() {
        let mut editor = Editor::default();
        let insert = |at, length| Edit::InsertNote {
            at,
            length,
            pitch: 65,
        };
        assert_eq!(editor.edit(insert(16, 1)), Err(NOTE_OUTSIDE_OUTLINE.into()));
        assert_eq!(editor.edit(insert(15, 2)), Err(NOTE_OUTSIDE_OUTLINE.into()));
        editor.edit(insert(14, 2)).unwrap();
        let note = editor.note_at(FIRST_TRACK, 14).unwrap();
        let update = |start, end| Edit::UpdateNote {
            at: note.start,
            id: note.id,
            start,
            end,
            pitch: note.pitch,
        };
        let before = editor.encode().unwrap();
        assert_eq!(
            editor.edit(update(15, 17)),
            Err(NOTE_OUTSIDE_OUTLINE.into())
        );
        assert_eq!(
            editor.edit(update(14, 17)),
            Err(NOTE_OUTSIDE_OUTLINE.into())
        );
        assert_eq!(editor.encode().unwrap(), before);

        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 14).unwrap().end, 16);
        editor.edit(update(14, 18)).unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 14).unwrap().end, 18);
    }

    #[test]
    fn viewport_factors_follow_note_alignment_and_meter_changes() {
        let mut editor = Editor::default();
        let factors = |editor: &Editor, from, through| {
            editor
                .view(from, through, from)
                .unwrap()
                .notes
                .into_iter()
                .map(|note| {
                    note.duration_factors
                        .into_iter()
                        .map(|factor| (factor.at, factor.length))
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        editor
            .edit(Edit::ResizeChord {
                at: 0,
                delta: -1,
                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 12,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetEvent {
                at: 12,
                lane: METER,
                value: 3,
            })
            .unwrap();
        for (at, length) in [(0, 4), (7, 4), (11, 7)] {
            editor
                .edit(Edit::InsertNote {
                    at,
                    length,
                    pitch: 65,
                })
                .unwrap();
        }
        assert_eq!(
            factors(&editor, 0, 24),
            [
                vec![(0, 4)],
                vec![(7, 1), (8, 2), (10, 1)],
                vec![(11, 1), (12, 6)],
            ]
        );
        assert_eq!(factors(&editor, 16, 18), [vec![(12, 6)]]);
    }

    #[test]
    fn viewport_labels_each_note_from_the_key_at_its_start() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetModulation {
                at: 16,
                modulation: Modulation::Semitones { amount: 2 },
            })
            .unwrap();
        for (at, length) in [(14, 3), (18, 2)] {
            editor
                .edit(Edit::InsertNote {
                    at,
                    length,
                    pitch: 65,
                })
                .unwrap();
        }
        // The first note starts in C even when the viewport and cursor are in D.
        let view = editor.view(16, 32, 18).unwrap();
        let labels: Vec<_> = view.notes.iter().map(|note| note.scale_degree).collect();
        assert_eq!(labels, ["4", "#2"]);
    }

    #[test]
    fn viewport_marks_scale_membership_using_each_notes_local_key() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetModulation {
                at: 16,
                modulation: Modulation::Fifths { amount: 1 },
            })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 0,
                length: 4,
                pitch: 66,
            })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 16,
                length: 4,
                pitch: 66,
            })
            .unwrap();

        let view = editor.view(0, 24, 16).unwrap();
        assert_eq!(
            view.notes
                .iter()
                .map(|note| note.in_scale)
                .collect::<Vec<_>>(),
            [false, true]
        );
    }

    #[test]
    fn viewport_marks_borrowed_chord_tones_at_the_sounding_boundary() {
        let mut editor = Editor::default();
        for edit in [
            Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            },
            Edit::SetDegree {
                at: 16,
                index: 3,
                seventh: false,
            },
            Edit::ChangeSymbol {
                at: 16,
                direction: 1,
            },
            Edit::OffsetChordTail { at: 0, delta: -1 },
        ] {
            editor.edit(edit).unwrap();
        }
        for (at, pitch) in [(14, 68), (15, 68), (16, 66), (17, 72)] {
            editor
                .edit(Edit::InsertNote {
                    at,
                    length: 1,
                    pitch,
                })
                .unwrap();
        }

        let view = editor.view(0, 24, 15).unwrap();
        assert_eq!(view.chords[1].resolved, "Fm");
        assert_eq!(
            view.notes
                .iter()
                .map(|note| (note.in_scale, note.chromatic_chord_tone))
                .collect::<Vec<_>>(),
            [(false, false), (false, true), (false, false), (true, false)]
        );
    }

    #[test]
    fn scale_movement_uses_each_notes_resolved_key_and_is_undoable() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 20,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetModulation {
                at: 16,
                modulation: Modulation::Semitones { amount: 2 },
            })
            .unwrap();
        for (at, pitch) in [(8, 64), (20, 65)] {
            editor
                .edit(Edit::InsertNote {
                    at,
                    length: 2,
                    pitch,
                })
                .unwrap();
        }
        let first = editor.note_at(FIRST_TRACK, 8).unwrap();
        let last = editor.note_at(FIRST_TRACK, 20).unwrap();
        let before = editor.encode().unwrap();
        editor
            .edit(Edit::MoveNotePitch {
                from: NoteRef {
                    at: first.start,
                    id: first.id,
                },
                to: NoteRef {
                    at: last.start,
                    id: last.id,
                },
                direction: 1,
                constraint: PitchConstraint::Scale,
            })
            .unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 8).unwrap().pitch, 65);
        assert_eq!(editor.note_at(FIRST_TRACK, 20).unwrap().pitch, 66);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 20).unwrap().pitch, 66);
    }

    #[test]
    fn chord_movement_uses_each_notes_sounding_chord_and_leaves_no_chord_notes_alone() {
        let mut editor = Editor::default();
        for edit in [
            Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            },
            Edit::InsertChord {
                at: 20,
                length: None,

                allow_removal: false,
            },
            Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            },
            Edit::SetDegree {
                at: 16,
                index: 3,
                seventh: false,
            },
            Edit::ChangeSymbol {
                at: 16,
                direction: 1,
            },
            Edit::OffsetChordTail { at: 0, delta: -1 },
        ] {
            editor.edit(edit).unwrap();
        }
        for (at, pitch) in [(0, 61), (15, 67), (20, 65)] {
            editor
                .edit(Edit::InsertNote {
                    at,
                    length: 1,
                    pitch,
                })
                .unwrap();
        }
        let first = editor.note_at(FIRST_TRACK, 0).unwrap();
        let last = editor.note_at(FIRST_TRACK, 20).unwrap();
        let before = editor.encode().unwrap();
        let view = editor.view(0, 24, 15).unwrap();
        assert_eq!(view.chords[1].pitch_classes, (1 << 0) | (1 << 5) | (1 << 8));
        assert_eq!(view.chords[1].root_pitch_class, Some(5));
        assert_eq!(view.chords[2].pitch_classes, 0);
        assert_eq!(view.chords[2].root_pitch_class, None);
        editor
            .edit(Edit::MoveNotePitch {
                from: NoteRef {
                    at: first.start,
                    id: first.id,
                },
                to: NoteRef {
                    at: last.start,
                    id: last.id,
                },
                direction: 1,
                constraint: PitchConstraint::Chord,
            })
            .unwrap();
        let pitches =
            |editor: &Editor| [0, 15, 20].map(|at| editor.note_at(FIRST_TRACK, at).unwrap().pitch);
        assert_eq!(pitches(&editor), [64, 68, 65]);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
    }

    #[test]
    fn move_note_range_preserves_gaps_lengths_and_history() {
        let mut editor = Editor::default();
        for (at, length, pitch) in [(2, 2, 60), (6, 3, 64), (13, 2, 67)] {
            editor.edit(Edit::InsertNote { at, length, pitch }).unwrap();
        }
        let move_range = |editor: &mut Editor, first, last, delta| {
            let from = NoteRef {
                at: first,
                id: editor.note_at(FIRST_TRACK, first).unwrap().id,
            };
            let to = NoteRef {
                at: last,
                id: editor.note_at(FIRST_TRACK, last).unwrap().id,
            };
            editor.edit(Edit::MoveNoteRange { from, to, delta })
        };
        let before = editor.encode().unwrap();
        assert!(move_range(&mut editor, 2, 6, -3).is_err());
        assert!(move_range(&mut editor, 2, 6, 5).is_err());
        assert_eq!(editor.encode().unwrap(), before);

        move_range(&mut editor, 2, 6, 4).unwrap();
        let first = editor.note_at(FIRST_TRACK, 6).unwrap();
        let last = editor.note_at(FIRST_TRACK, 10).unwrap();
        assert_eq!(
            (first.end, first.pitch, last.end, last.pitch),
            (8, 60, 13, 64)
        );
        let after = editor.encode().unwrap();
        assert_eq!(Editor::decode(&after).unwrap().encode().unwrap(), after);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.encode().unwrap(), after);
        move_range(&mut editor, 6, 10, -4).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
    }

    #[test]
    fn edits_keep_note_identity_across_time_moves_history_and_outline_splices() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::ResizeChord {
                at: 16,
                delta: 3,
                allow_removal: false,
            })
            .unwrap();
        for (at, pitch) in [(20, 65), (28, 67)] {
            editor
                .edit(Edit::InsertNote {
                    at,
                    length: 2,
                    pitch,
                })
                .unwrap();
        }
        let first = editor.note_at(FIRST_TRACK, 20).unwrap();
        let edit = |id, start, end| Edit::UpdateNote {
            at: 20,
            id,
            start,
            end,
            pitch: 77,
        };
        let before = editor.encode().unwrap();
        assert!(editor.edit(edit(first.id + 1, 22, 26)).is_err());
        assert!(editor.edit(edit(first.id, 26, 29)).is_err());
        assert!(editor.edit(edit(first.id, 20, 20)).is_err());
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(edit(first.id, 24, 28)).unwrap();
        let moved = editor.note_at(FIRST_TRACK, 24).unwrap();
        assert_eq!((moved.id, moved.end, moved.pitch), (first.id, 28, 77));
        assert!(editor.note_at(FIRST_TRACK, 20).is_none());
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(Edit::Redo).unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        let shifted = editor.note_at(FIRST_TRACK, 28).unwrap();
        assert_eq!((shifted.id, shifted.end), (first.id, 32));
        let neighbor = editor.view(0, 12, 28).unwrap();
        assert!(neighbor.notes.is_empty());
        assert_eq!(neighbor.note_here.unwrap().id, first.id);
        assert_eq!(neighbor.note_next.unwrap().start, 32);
        editor
            .edit(Edit::DeleteNote {
                at: 28,
                id: first.id,
            })
            .unwrap();
        assert!(editor.note_at(FIRST_TRACK, 28).is_none());
        editor.edit(Edit::Undo).unwrap();
        let loaded = Editor::decode(&editor.encode().unwrap()).unwrap();
        assert_eq!(loaded.note_at(FIRST_TRACK, 28).unwrap().id, first.id);
    }

    #[test]
    fn range_deletion_is_atomic_and_undoable() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::ResizeChord {
                at: 0,
                delta: 4,
                allow_removal: false,
            })
            .unwrap();
        for at in [20, 24, 28] {
            editor
                .edit(Edit::InsertNote {
                    at,
                    length: 2,
                    pitch: 65,
                })
                .unwrap();
        }
        let selected = [20, 24, 28].map(|at| {
            let note = editor.note_at(FIRST_TRACK, at).unwrap();
            NoteRef { at, id: note.id }
        });
        let before = editor.encode().unwrap();
        let invalid = NoteRef {
            at: selected[1].at,
            id: selected[1].id + 100,
        };
        assert!(editor
            .edit(Edit::DeleteNoteRange {
                from: NoteRef {
                    at: selected[0].at,
                    id: selected[0].id
                },
                to: invalid,
            })
            .is_err());
        assert_eq!(editor.encode().unwrap(), before);

        editor
            .edit(Edit::DeleteNoteRange {
                from: NoteRef {
                    at: selected[0].at,
                    id: selected[0].id,
                },
                to: NoteRef {
                    at: selected[2].at,
                    id: selected[2].id,
                },
            })
            .unwrap();
        assert!([20, 24, 28]
            .iter()
            .all(|&at| editor.note_at(FIRST_TRACK, at).is_none()));
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(Edit::Redo).unwrap();
        assert!([20, 24, 28]
            .iter()
            .all(|&at| editor.note_at(FIRST_TRACK, at).is_none()));
    }

    #[test]
    fn vocal_pronunciation_follows_note_edits_and_round_trips_with_undo() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 8,
                length: 2,
                pitch: 69,
            })
            .unwrap();
        let note = editor.note_at(FIRST_TRACK, 8).unwrap();
        let set_pron = |pron: Option<String>| Edit::SetNotePron {
            at: 8,
            id: note.id,
            pron,
        };
        let before = editor.encode().unwrap();
        assert!(editor.edit(set_pron(Some("kana".into()))).is_err());
        assert_eq!(editor.encode().unwrap(), before);

        editor.edit(set_pron(Some("kya".into()))).unwrap();
        assert_eq!(
            editor.note_at(FIRST_TRACK, 8).unwrap().pron.as_deref(),
            Some("kya")
        );
        editor
            .edit(Edit::UpdateNote {
                at: 8,
                id: note.id,
                start: 12,
                end: 18,
                pitch: 74,
            })
            .unwrap();
        assert_eq!(
            editor.note_at(FIRST_TRACK, 12).unwrap().pron.as_deref(),
            Some("kya")
        );
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(
            editor.note_at(FIRST_TRACK, 8).unwrap().pron.as_deref(),
            Some("kya")
        );
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 8).unwrap().pron, None);
        editor.edit(Edit::Redo).unwrap();
        let loaded = Editor::decode(&editor.encode().unwrap()).unwrap();
        assert_eq!(
            loaded.note_at(FIRST_TRACK, 8).unwrap().pron.as_deref(),
            Some("kya")
        );
    }

    #[test]
    fn preview_from_cursor_carries_tempo_and_clips_only_sounding_notes() {
        let mut editor = Editor::default();
        for edit in [
            Edit::ResizeChord {
                at: 0,
                delta: -3,
                allow_removal: false,
            },
            Edit::InsertChord {
                at: 4,
                length: Some(8),
                allow_removal: false,
            },
            Edit::InsertChord {
                at: 12,
                length: Some(4),
                allow_removal: false,
            },
            Edit::SetDegree {
                at: 4,
                index: 0,
                seventh: false,
            },
            Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            },
            Edit::SetTempoChange {
                at: 4,
                change: TempoChange::Addition { amount: 12 },
            },
            Edit::SetTempoChange {
                at: 12,
                change: TempoChange::Rate { percent: 50 },
            },
            Edit::InsertNote {
                at: 0,
                length: 2,
                pitch: 64,
            },
            Edit::InsertNote {
                at: 6,
                length: 4,
                pitch: 65,
            },
            Edit::InsertNote {
                at: 12,
                length: 4,
                pitch: 67,
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let preview = editor.preview_from(8);
        assert_eq!(preview.start, 8);
        assert_eq!(preview.tempos, [(8, 120), (12, 60)]);
        let vocal = &preview.tracks[0].notes;
        assert_eq!(
            vocal
                .iter()
                .map(|note| (note.start, note.end, note.pitch))
                .collect::<Vec<_>>(),
            [(8, 10, 65), (12, 16, 67)]
        );
        assert_eq!((preview.bass[0].start, preview.bass[0].end), (8, 12));
        let next = editor.preview_from(10);
        assert_eq!(next.tracks[0].notes[0].start, 12);
        assert!(editor.preview_from(16).tracks[0].notes.is_empty());
    }

    #[test]
    fn composition_and_history() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 4,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::ChangeSymbol {
                at: 0,
                direction: 3,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 14,
                length: 4,
                pitch: 64,
            })
            .unwrap();
        assert!(editor
            .edit(Edit::InsertNote {
                at: 17,
                length: 2,
                pitch: 65
            })
            .is_err());
        assert_eq!(editor.view(16, 24, 16).unwrap().notes.len(), 1);
        assert_eq!(editor.preview().keys.len(), 4);
        assert_eq!(editor.preview().keys[0].end, 16);
        editor.edit(Edit::Undo).unwrap();
        assert!(editor.preview().tracks[0].notes.is_empty());
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.preview().tracks[0].notes[0].end, 18);
    }

    #[test]
    fn anticipation_and_bass_use_the_nominal_key_after_structure_edit() {
        let mut editor = Editor::default();
        let edits = [
            Edit::SetInitialKey { value: 12 },
            Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            },
            Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            },
            Edit::SetEvent {
                at: 16,
                lane: SECTION,
                value: 3,
            },
            Edit::SetModulation {
                at: 16,
                modulation: Modulation::Semitones { amount: 2 },
            },
            Edit::SetTempoChange {
                at: 16,
                change: TempoChange::Addition { amount: 20 },
            },
            Edit::SetDegree {
                at: 16,
                index: 0,
                seventh: false,
            },
            Edit::OffsetChordTail { at: 0, delta: -1 },
            Edit::SetBass {
                at: 16,
                index: Some(10),
            },
        ];
        for edit in edits {
            editor.edit(edit).unwrap();
        }
        let preview = editor.preview();
        assert_eq!(preview.tempos, vec![(0, 108), (16, 128)]);
        assert_eq!((preview.bass[1].start, preview.bass[1].pitch), (15, 41));
        assert_eq!(preview.keys[0].end, 15);
        let view = editor.view(0, 32, 16).unwrap();
        assert_eq!(view.chords[1].resolved, "Dm/F");
        assert_eq!(view.chords[1].label, "Ⅰm/♭Ⅲ");
        editor
            .edit(Edit::ResizeChord {
                at: 0,
                delta: -1,
                allow_removal: false,
            })
            .unwrap();
        assert_eq!(editor.view(0, 32, 12).unwrap().chords[1].start, 12);
        assert_eq!(editor.view(0, 32, 12).unwrap().context[KEY].at, 12);
        assert_eq!(editor.preview().tempos[1].0, 12);
        editor.edit(Edit::Undo).unwrap();
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.view(0, 32, 16).unwrap().chords[1].bass, None);
    }

    #[test]
    fn moving_an_event_is_atomic_and_undoable() {
        let mut editor = Editor::default();
        for at in [16, 20, 24] {
            editor
                .edit(Edit::InsertChord {
                    at,
                    length: Some(4),
                    allow_removal: false,
                })
                .unwrap();
        }
        assert!(editor
            .edit(Edit::SetTempoChange {
                at: 15,
                change: TempoChange::Addition { amount: 12 },
            })
            .is_err());
        editor
            .edit(Edit::SetTempoChange {
                at: 16,
                change: TempoChange::Addition { amount: 22 },
            })
            .unwrap();
        editor
            .edit(Edit::SetTempoChange {
                at: 24,
                change: TempoChange::Addition { amount: 30 },
            })
            .unwrap();
        assert!(editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: TEMPO,
                to: 24,
            })
            .is_err());
        assert!(editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: TEMPO,
                to: 15
            })
            .is_err());
        editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: TEMPO,
                to: 20,
            })
            .unwrap();
        assert_eq!(
            editor.preview().tempos,
            vec![(0, 108), (20, 130), (24, 160)]
        );
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(
            editor.preview().tempos,
            vec![(0, 108), (16, 130), (24, 160)]
        );
    }

    #[test]
    fn section_navigation_and_changes_keep_block_boundaries_and_order() {
        let mut editor = Editor::default();
        for at in [16, 20, 24, 28] {
            editor
                .edit(Edit::InsertChord {
                    at,
                    length: Some(4),
                    allow_removal: false,
                })
                .unwrap();
        }
        for (at, value) in [(0, 0), (16, 1), (28, 2)] {
            editor
                .edit(Edit::SetEvent {
                    at,
                    lane: SECTION,
                    value,
                })
                .unwrap();
        }
        let view = editor.view(20, 24, 20).unwrap();
        assert_eq!(view.context[SECTION].at, 16);
        assert_eq!(view.next_section, Some(28));
        let view = editor.view(16, 16, 16).unwrap();
        assert_eq!(view.previous_section, Some(0));
        let move_section = |at, to| Edit::MoveEvent {
            at,
            lane: SECTION,
            to,
        };
        let delete_section = |at| Edit::DeleteEvent { at, lane: SECTION };
        assert!(editor.edit(move_section(0, 20)).is_err());
        assert!(editor.edit(delete_section(0)).is_err());
        assert!(editor.edit(move_section(16, 17)).is_err());
        assert!(editor.edit(move_section(16, 28)).is_err());
        editor.edit(move_section(16, 20)).unwrap();
        assert_eq!(editor.view(20, 24, 20).unwrap().context[SECTION].at, 20);
        editor.edit(delete_section(20)).unwrap();
        let view = editor.view(20, 24, 20).unwrap();
        assert_eq!((view.context[SECTION].at, view.chord_start), (0, 20));
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.view(20, 24, 20).unwrap().context[SECTION].at, 20);
    }

    #[test]
    fn later_keys_and_midi_follow_initial_key_and_earlier_modulation() {
        let mut editor = Editor::default();
        for edit in [
            Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            },
            Edit::ResizeChord {
                at: 16,
                delta: 3,
                allow_removal: false,
            },
            Edit::InsertChord {
                at: 32,
                length: None,

                allow_removal: false,
            },
            Edit::ResizeChord {
                at: 32,
                delta: 3,
                allow_removal: false,
            },
            Edit::SetModulation {
                at: 16,
                modulation: Modulation::Fifths { amount: 1 },
            },
            Edit::SetModulation {
                at: 32,
                modulation: Modulation::Relative,
            },
            Edit::SetDegree {
                at: 16,
                index: 0,
                seventh: false,
            },
            Edit::SetDegree {
                at: 32,
                index: 0,
                seventh: false,
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let check = |editor: &Editor, expected: [&str; 2], bass: [u8; 2], key: &str| {
            let view = editor.view(0, 48, 32).unwrap();
            assert_eq!(view.context[KEY].label, key);
            assert_eq!(
                [
                    view.chords[1].resolved.as_str(),
                    view.chords[2].resolved.as_str()
                ],
                expected
            );
            assert_eq!(
                editor
                    .preview()
                    .bass
                    .iter()
                    .map(|note| note.pitch)
                    .collect::<Vec<_>>(),
                bass
            );
            assert_eq!(
                view.events
                    .iter()
                    .find(|event| event.at == 32)
                    .unwrap()
                    .modulation,
                Some(Modulation::Relative)
            );
        };
        check(&editor, ["G", "Em"], [43, 40], "E minor");
        editor.edit(Edit::SetInitialKey { value: 2 }).unwrap();
        check(&editor, ["A", "G♭m"], [45, 42], "G♭ minor");
        editor
            .edit(Edit::SetModulation {
                at: 16,
                modulation: Modulation::Semitones { amount: 2 },
            })
            .unwrap();
        check(&editor, ["E", "D♭m"], [40, 37], "D♭ minor");
        editor.edit(Edit::Undo).unwrap();
        check(&editor, ["A", "G♭m"], [45, 42], "G♭ minor");
        editor.edit(Edit::Undo).unwrap();
        check(&editor, ["G", "Em"], [43, 40], "E minor");
        editor.edit(Edit::Redo).unwrap();
        editor.edit(Edit::Redo).unwrap();
        check(&editor, ["E", "D♭m"], [40, 37], "D♭ minor");
        editor
            .edit(Edit::InsertChord {
                at: 48,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        assert!(editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: KEY,
                to: 33
            })
            .is_err());
        editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: KEY,
                to: 48,
            })
            .unwrap();
        check(&editor, ["D", "Bm"], [38, 47], "B minor");
        editor.edit(Edit::Undo).unwrap();
        editor
            .edit(Edit::DeleteEvent { at: 16, lane: KEY })
            .unwrap();
        check(&editor, ["D", "Bm"], [38, 47], "B minor");
        assert!(editor
            .edit(Edit::SetEvent {
                at: 16,
                lane: KEY,
                value: 7
            })
            .is_err());
        assert!(editor
            .edit(Edit::SetModulation {
                at: 0,
                modulation: Modulation::Parallel
            })
            .is_err());
    }

    #[test]
    fn cross_bar_chords_and_event_boundaries() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::ResizeChord {
                at: 0,
                delta: 2,
                allow_removal: false,
            })
            .unwrap();
        assert_eq!(editor.preview().keys[0].end, 24);
        assert!(editor
            .edit(Edit::SetEvent {
                at: 7,
                lane: SECTION,
                value: 3,
            })
            .is_err());
        assert!(editor
            .edit(Edit::SetTempoChange {
                at: 7,
                change: TempoChange::Addition { amount: 12 },
            })
            .is_err());
        assert!(editor
            .edit(Edit::SetEvent {
                at: 7,
                lane: METER,
                value: 1
            })
            .is_err());
        assert!(editor
            .edit(Edit::SetEvent {
                at: 16,
                lane: METER,
                value: 1
            })
            .is_err());
        let change = Edit::SetModulation {
            at: 10,
            modulation: Modulation::Fifths { amount: 1 },
        };
        assert!(editor.edit(change).is_err());
        assert!(editor
            .edit(Edit::InsertChord {
                at: 10,
                length: None,

                allow_removal: false,
            })
            .is_err());
        assert!(editor
            .edit(Edit::InsertChord {
                at: 12,
                length: None,

                allow_removal: false,
            })
            .is_err());
        editor
            .edit(Edit::ResizeChord {
                at: 0,
                delta: -2,
                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetDegree {
                at: 16,
                index: 0,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetModulation {
                at: 16,
                modulation: Modulation::Fifths { amount: 1 },
            })
            .unwrap();
        let view = editor.view(0, 32, 18).unwrap();
        assert_eq!(view.chord_start, 16);
        assert_eq!((view.chords[0].end, view.chords[1].end), (16, 20));
        assert_eq!(
            (&*view.chords[0].resolved, &*view.chords[1].resolved),
            ("C", "G")
        );
        assert_eq!(editor.preview().bass[1].pitch, 43);
    }

    #[test]
    fn meter_starts_a_new_bar_after_a_partial_measure_and_follows_chord_edits() {
        let mut editor = Editor::default();
        for edit in [
            Edit::ResizeChord {
                at: 0,
                delta: -2,
                allow_removal: false,
            },
            Edit::InsertChord {
                at: 8,
                length: None,

                allow_removal: false,
            },
            Edit::InsertNote {
                at: 7,
                length: 3,
                pitch: 64,
            },
            Edit::SetEvent {
                at: 8,
                lane: METER,
                value: 1,
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let bars = |editor: &Editor| {
            timeline::marks(&editor.events, 0, 28)
                .into_iter()
                .filter(|mark| mark.is_bar())
                .map(|mark| mark.at)
                .collect::<Vec<_>>()
        };
        assert_eq!(bars(&editor), [0, 8, 20]);
        let melody = &editor.preview().tracks[0].notes;
        assert_eq!(melody.len(), 1);
        assert_eq!(
            (melody[0].start, melody[0].end, melody[0].pitch),
            (7, 10, 64)
        );
        let before = editor.encode().unwrap();
        let id = editor.anchor_at(8);
        editor
            .edit(Edit::ResizeChord {
                at: 0,
                delta: 1,
                allow_removal: false,
            })
            .unwrap();
        assert_eq!(bars(&editor), [0, 12, 24]);
        assert_eq!(editor.anchor_at(12), id);
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&7].end, 14);
        editor
            .edit(Edit::ResizeChord {
                at: 0,
                delta: -1,
                allow_removal: true,
            })
            .unwrap();
        assert_eq!(bars(&editor), [0, 8, 20]);
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&7].end, 10);
        assert_eq!(editor.chords.len(), 2);
        let saved = editor.encode().unwrap();
        assert_eq!(Editor::decode(&saved).unwrap().encode().unwrap(), saved);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(bars(&editor), [0, 12, 24]);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        assert!(editor
            .edit(Edit::InsertChord {
                at: 8,
                length: None,
                allow_removal: false,
            })
            .unwrap_err()
            .starts_with("Confirm removal: 0 notes removed, 1 notes shortened"));
        editor
            .edit(Edit::InsertChord {
                at: 8,
                length: None,
                allow_removal: true,
            })
            .unwrap();
        assert_eq!(editor.events[METER].get(&12), Some(&1));
        assert_eq!(editor.anchor_at(12), id);
    }

    #[test]
    fn moving_meter_across_compound_beats_follows_its_destination_chord() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 20,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetEvent {
                at: 16,
                lane: METER,
                value: 3,
            })
            .unwrap();
        editor
            .edit(Edit::SetEvent {
                at: 22,
                lane: METER,
                value: 1,
            })
            .unwrap();
        let target_id = editor.anchor_at(16).unwrap();
        editor
            .edit(Edit::DeleteEvent {
                at: 16,
                lane: METER,
            })
            .unwrap();
        assert_eq!(
            editor.events[METER].keys().copied().collect::<Vec<_>>(),
            [20]
        );
        assert_eq!(editor.anchor_position(target_id), Some(16));
        editor.edit(Edit::Undo).unwrap();
        let destination = editor.anchor_at(22).unwrap();
        assert!(editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: METER,
                to: 22
            })
            .is_err());
        editor
            .edit(Edit::DeleteEvent {
                at: 22,
                lane: METER,
            })
            .unwrap();
        editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: METER,
                to: 22,
            })
            .unwrap();
        assert_eq!(editor.events[METER].get(&20), Some(&3));
        assert_eq!(editor.anchor_position(destination), Some(20));
    }

    #[test]
    fn insert_and_lengthen_a_chord_move_the_chorus_and_its_anchors() {
        let mut editor = Editor::default();
        for edit in [
            Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            },
            Edit::SetEvent {
                at: 16,
                lane: SECTION,
                value: 3,
            },
            Edit::SetTempoChange {
                at: 16,
                change: TempoChange::Addition { amount: 10 },
            },
            Edit::SetModulation {
                at: 16,
                modulation: Modulation::Fifths { amount: 1 },
            },
            Edit::InsertNote {
                at: 12,
                length: 4,
                pitch: 60,
            },
            Edit::InsertNote {
                at: 16,
                length: 2,
                pitch: 64,
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let original = editor.encode().unwrap();
        let chorus = editor.anchors[&16];
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::ResizeChord {
                at: 16,
                delta: 31,
                allow_removal: false,
            })
            .unwrap();
        assert_eq!(
            editor.chords.keys().copied().collect::<Vec<_>>(),
            [0, 16, 144]
        );
        assert_eq!(
            editor
                .view(0, 160, 144)
                .unwrap()
                .chords
                .iter()
                .map(|chord| timeline::marks(&editor.events, chord.start, chord.end - 1).len())
                .collect::<Vec<_>>(),
            [4, 32, 1]
        );
        assert_eq!(editor.anchors[&144], chorus);
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&12].end, 16);
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&144].end, 146);
        assert!(editor.events[SECTION].contains_key(&144));
        assert!(editor.tempo_changes.contains_key(&144));
        assert!(editor.modulations.contains_key(&144));
        let inserted = editor.encode().unwrap();
        assert_eq!(
            Editor::decode(&inserted).unwrap().encode().unwrap(),
            inserted
        );
        editor.edit(Edit::Undo).unwrap();
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), original);
        editor.edit(Edit::Redo).unwrap();
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.encode().unwrap(), inserted);
    }

    #[test]
    fn meter_edit_keeps_notes_and_events_on_their_shared_beats() {
        let mut editor = Editor::default();
        for edit in [
            Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            },
            Edit::SetEvent {
                at: 16,
                lane: SECTION,
                value: 3,
            },
            Edit::InsertNote {
                at: 18,
                length: 2,
                pitch: 60,
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let anchor = editor.anchors[&18];
        let original = editor.encode().unwrap();
        editor
            .edit(Edit::SetEvent {
                at: 16,
                lane: METER,
                value: 3,
            })
            .unwrap();
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&19].end, 22);
        assert_eq!(editor.events[SECTION][&16], 3);
        assert_eq!(editor.anchors[&19], anchor);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), original);
    }

    #[test]
    fn shrinking_and_deleting_trim_notes_only_after_confirmation() {
        let mut editor = Editor::default();
        for edit in [
            Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            },
            Edit::SetModulation {
                at: 16,
                modulation: Modulation::Fifths { amount: 1 },
            },
            Edit::InsertNote {
                at: 10,
                length: 4,
                pitch: 60,
            },
            Edit::InsertNote {
                at: 17,
                length: 2,
                pitch: 64,
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let original = editor.encode().unwrap();
        let shrink = |allow| Edit::ResizeChord {
            at: 0,
            delta: -1,
            allow_removal: allow,
        };
        assert!(editor
            .edit(shrink(false))
            .unwrap_err()
            .starts_with("Confirm removal:"));
        assert_eq!(editor.encode().unwrap(), original);
        editor.edit(shrink(true)).unwrap();
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&10].end, 12);
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&13].end, 15);
        assert!(editor.modulations.contains_key(&12));
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), original);
        let delete = |allow| Edit::DeleteChord {
            at: 16,
            keep_modulation: false,
            allow_removal: allow,
        };
        assert!(editor
            .edit(delete(false))
            .unwrap_err()
            .starts_with("Confirm removal:"));
        editor.edit(delete(true)).unwrap();
        assert_eq!(editor.tracks[&FIRST_TRACK].notes.len(), 1);
        assert!(editor.modulations.is_empty());
    }

    #[test]
    fn inserting_a_chord_truncates_a_note_crossing_its_boundary() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 14,
                length: 4,
                pitch: 60,
            })
            .unwrap();
        assert!(editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,
                allow_removal: false,
            })
            .unwrap_err()
            .starts_with("Confirm removal: 0 notes removed, 1 notes shortened"));
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,
                allow_removal: true,
            })
            .unwrap();
        assert_eq!(editor.tracks[&FIRST_TRACK].notes.len(), 1);
        assert_eq!(editor.tracks[&FIRST_TRACK].notes[&14].end, 16);
    }

    #[test]
    fn merge_chords_keeps_the_left_chord_and_protects_boundary_events() {
        let mut editor = Editor::default();
        for at in [16, 20] {
            editor
                .edit(Edit::InsertChord {
                    at,
                    length: None,
                    allow_removal: false,
                })
                .unwrap();
        }
        for (at, index) in [(0, 0), (16, 4)] {
            editor
                .edit(Edit::SetDegree {
                    at,
                    index,
                    seventh: false,
                })
                .unwrap();
        }
        editor
            .edit(Edit::OffsetChordTail { at: 16, delta: -2 })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 14,
                length: 4,
                pitch: 60,
            })
            .unwrap();
        let merge = || Edit::MergeChords { left: 0, right: 16 };
        assert!(editor
            .edit(Edit::MergeChords { left: 0, right: 20 })
            .is_err());
        editor
            .edit(Edit::SetEvent {
                at: 16,
                lane: SECTION,
                value: 1,
            })
            .unwrap();
        let with_event = editor.encode().unwrap();
        assert!(editor.edit(merge()).is_err());
        assert_eq!(editor.encode().unwrap(), with_event);
        editor.edit(Edit::Undo).unwrap();

        let before = editor.encode().unwrap();
        editor.edit(merge()).unwrap();
        let view = editor.view(0, 24, 0).unwrap();
        assert_eq!(view.chords.len(), 2);
        let merged = &view.chords[0];
        assert_eq!((merged.start, merged.end, merged.sounding_end), (0, 20, 18));
        assert_eq!(merged.resolved, "C");
        assert_eq!(view.outline_end, 24);
        assert_eq!((view.notes[0].note.start, view.notes[0].note.end), (14, 18));
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
    }

    #[test]
    fn split_chord_keeps_notes_and_outer_sounding_boundaries() {
        let mut editor = Editor::default();
        for (at, length) in [(16, 16), (32, 4)] {
            editor
                .edit(Edit::InsertChord {
                    at,
                    length: Some(length),
                    allow_removal: false,
                })
                .unwrap();
        }
        editor
            .edit(Edit::SetDegree {
                at: 16,
                index: 0,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::OffsetChordTail { at: 0, delta: -2 })
            .unwrap();
        editor
            .edit(Edit::OffsetChordTail { at: 16, delta: 2 })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 21,
                length: 7,
                pitch: 60,
            })
            .unwrap();
        let before = editor.encode().unwrap();

        assert!(editor
            .edit(Edit::SplitChord {
                at: 16,
                boundary: 23
            })
            .is_err());
        assert_eq!(editor.encode().unwrap(), before);
        editor
            .edit(Edit::SplitChord {
                at: 16,
                boundary: 24,
            })
            .unwrap();

        let view = editor.view(0, 36, 16).unwrap();
        let left = &view.chords[1];
        let right = &view.chords[2];
        assert_eq!(
            (left.start, left.end, left.sounding, left.sounding_end),
            (16, 24, 14, 24)
        );
        assert_eq!(
            (right.start, right.end, right.sounding, right.sounding_end),
            (24, 32, 24, 34)
        );
        assert_eq!(left.label, right.label);
        assert_eq!(view.outline_end, 36);
        assert_eq!(view.notes.len(), 1);
        assert_eq!((view.notes[0].note.start, view.notes[0].note.end), (21, 28));

        let after = editor.encode().unwrap();
        assert_eq!(Editor::decode(&after).unwrap().encode().unwrap(), after);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.encode().unwrap(), after);
    }

    #[test]
    fn chord_tail_rejects_zero_length_neighbors_atomically() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 20,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::OffsetChordTail { at: 0, delta: 2 })
            .unwrap();
        let before = editor.encode().unwrap();
        assert!(editor
            .edit(Edit::OffsetChordTail { at: 16, delta: -2 })
            .unwrap_err()
            .contains("positive sounding duration"));
        assert_eq!(editor.encode().unwrap(), before);
    }

    #[test]
    fn chord_tail_requires_a_following_block() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            })
            .unwrap();
        let before = editor.encode().unwrap();
        let undo_count = editor.undo.len();
        for delta in [-1, 1] {
            editor.edit(Edit::OffsetChordTail { at: 0, delta }).unwrap();
        }
        assert_eq!(editor.encode().unwrap(), before);
        assert_eq!(editor.undo.len(), undo_count);
        assert_eq!(editor.preview().bass[0].end, 16);

        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::OffsetChordTail { at: 0, delta: 2 })
            .unwrap();
        let view = editor.view(0, 24, 0).unwrap();
        assert_eq!(
            (view.chords[0].sounding_end, view.chords[1].sounding),
            (18, 18)
        );
        assert_eq!(view.outline_end, 20);
        assert_eq!(editor.preview().bass[0].end, 18);
    }

    #[test]
    fn deleting_a_chord_range_confirms_losses_and_splices_once() {
        let mut editor = Editor::default();
        for at in [16, 20, 24] {
            editor
                .edit(Edit::InsertChord {
                    at,
                    length: None,
                    allow_removal: false,
                })
                .unwrap();
        }
        editor
            .edit(Edit::SetModulation {
                at: 20,
                modulation: Modulation::Semitones { amount: 2 },
            })
            .unwrap();
        let delete = |allow_removal| Edit::DeleteChordRange {
            first: 16,
            last: 20,
            allow_removal,
        };
        assert_eq!(
            editor.edit(delete(false)).unwrap_err(),
            "Confirm removal: 0 notes removed, 0 notes shortened, 1 timeline events removed."
        );
        for (at, length, pitch) in [(14, 4, 60), (19, 4, 64), (25, 2, 67)] {
            editor.edit(Edit::InsertNote { at, length, pitch }).unwrap();
        }
        let before = editor.encode().unwrap();
        let surviving_id = editor.note_at(FIRST_TRACK, 25).unwrap().id;
        assert_eq!(
            editor.edit(delete(false)).unwrap_err(),
            "Confirm removal: 1 notes removed, 1 notes shortened, 1 timeline events removed."
        );
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(delete(true)).unwrap();
        assert_eq!(editor.chords.keys().copied().collect::<Vec<_>>(), [0, 16]);
        assert_eq!(editor.harmony_end(), 20);
        assert!(editor.modulations.is_empty());
        assert_eq!(editor.tracks[&FIRST_TRACK].notes.len(), 2);
        assert_eq!(editor.note_at(FIRST_TRACK, 14).unwrap().end, 16);
        let surviving = editor.note_at(FIRST_TRACK, 17).unwrap();
        assert_eq!((surviving.id, surviving.end), (surviving_id, 19));
        let after = editor.encode().unwrap();
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.encode().unwrap(), after);
    }

    #[test]
    fn deleting_the_final_chord_resets_the_new_end_and_undo_restores_the_boundary() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::OffsetChordTail { at: 0, delta: 2 })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 18,
                length: 2,
                pitch: 65,
            })
            .unwrap();
        let delete = |allow_removal| Edit::DeleteChord {
            at: 16,
            keep_modulation: false,
            allow_removal,
        };
        let before = editor.encode().unwrap();
        assert!(editor
            .edit(delete(false))
            .unwrap_err()
            .starts_with("Confirm removal: 1 notes removed"));
        assert_eq!(editor.encode().unwrap(), before);
        editor.edit(delete(true)).unwrap();
        assert_eq!(editor.view(0, 24, 0).unwrap().outline_end, 16);
        assert_eq!(editor.slot(0).unwrap().tail_offset, 0);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
    }

    #[test]
    fn initial_meter_resizes_the_empty_placeholder_and_undo_restores_it() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::SetEvent {
                at: 0,
                lane: METER,
                value: 3,
            })
            .unwrap();
        assert_eq!(editor.view(0, 32, 0).unwrap().chord_end, 12);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.view(0, 32, 0).unwrap().chord_end, 16);
    }

    #[test]
    fn inserting_between_blocks_preserves_the_following_chord_and_can_be_undone() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetDegree {
                at: 16,
                index: 0,
                seventh: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,

                allow_removal: false,
            })
            .unwrap();
        let view = editor.view(0, 40, 18).unwrap();
        assert_eq!(
            (view.previous_chord, view.chord_start, view.next_chord),
            (Some(0), 16, Some(20))
        );
        assert_eq!(view.chords[1].label, "N.C.");
        assert_eq!(view.chords[2].resolved, "C");
        editor.edit(Edit::Undo).unwrap();
        let view = editor.view(0, 40, 18).unwrap();
        assert_eq!(view.chords.len(), 2);
        assert_eq!(view.chords[1].resolved, "C");
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.view(0, 40, 20).unwrap().chord_start, 20);
    }

    #[test]
    fn inserting_a_chord_truncates_crossing_notes_at_the_inserted_boundary() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: Some(16),
                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertNote {
                at: 12,
                length: 8,
                pitch: 60,
            })
            .unwrap();

        let insertion = || Edit::InsertChord {
            at: 16,
            length: Some(4),
            allow_removal: false,
        };
        assert!(editor
            .edit(insertion())
            .unwrap_err()
            .starts_with("Confirm removal: 0 notes removed, 1 notes shortened"));
        assert_eq!(editor.note_at(FIRST_TRACK, 12).unwrap().end, 20);

        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: Some(4),
                allow_removal: true,
            })
            .unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 12).unwrap().end, 16);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 12).unwrap().end, 20);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.note_at(FIRST_TRACK, 12).unwrap().end, 16);
    }

    #[test]
    fn repeated_chord_insertions_keep_the_focused_block_length() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: Some(16),

                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 32,
                length: Some(16),

                allow_removal: false,
            })
            .unwrap();

        let view = editor.view(0, 64, 32).unwrap();
        assert_eq!(
            view.chords
                .iter()
                .map(|chord| chord.end - chord.start)
                .collect::<Vec<_>>(),
            [16, 16, 16]
        );
    }

    #[test]
    fn downstream_tempo_labels_and_playback_follow_relative_changes() {
        let mut editor = Editor::default();
        for edit in [
            Edit::InsertChord {
                at: 16,
                length: Some(16),
                allow_removal: false,
            },
            Edit::InsertChord {
                at: 32,
                length: Some(16),
                allow_removal: false,
            },
            Edit::SetInitialTempo { value: 100 },
            Edit::SetTempoChange {
                at: 16,
                change: TempoChange::Addition { amount: 20 },
            },
            Edit::SetTempoChange {
                at: 32,
                change: TempoChange::Rate { percent: 75 },
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let check = |editor: &Editor, bpms: [u16; 3]| {
            assert_eq!(
                editor.preview().tempos,
                vec![(0, bpms[0]), (16, bpms[1]), (32, bpms[2])]
            );
            let view = editor.view(0, 48, 32).unwrap();
            assert_eq!(view.context[TEMPO].value, bpms[2]);
            let event = view.events.iter().find(|event| event.at == 32).unwrap();
            assert_eq!(event.tempo_change, Some(TempoChange::Rate { percent: 75 }));
            assert_eq!(event.label, format!("75% → {} BPM", bpms[2]));
        };
        check(&editor, [100, 120, 90]);
        editor.edit(Edit::SetInitialTempo { value: 110 }).unwrap();
        check(&editor, [110, 130, 97]);
        editor
            .edit(Edit::SetTempoChange {
                at: 16,
                change: TempoChange::Addition { amount: 30 },
            })
            .unwrap();
        check(&editor, [110, 140, 105]);
        assert!(editor.edit(Edit::SetInitialTempo { value: 240 }).is_err());
        assert!(editor
            .edit(Edit::SetEvent {
                at: 16,
                lane: TEMPO,
                value: 140
            })
            .is_err());
        check(&editor, [110, 140, 105]);
        editor.edit(Edit::Undo).unwrap();
        check(&editor, [110, 130, 97]);
        editor.edit(Edit::Redo).unwrap();
        check(&editor, [110, 140, 105]);
    }
}
