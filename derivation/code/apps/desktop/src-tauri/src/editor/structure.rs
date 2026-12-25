use super::*;

#[derive(Clone, Copy)]
enum Splice {
    Insert { at: u32, length: u32 },
    Remove { from: u32, to: u32 },
}

impl Splice {
    fn position(self, at: u32, right: bool) -> u32 {
        match self {
            Self::Insert { at: cut, length } if at > cut || (at == cut && right) => at + length,
            Self::Remove { from, to } if at >= from => at.saturating_sub(to - from).max(from),
            _ => at,
        }
    }

    fn removes(self, at: u32) -> bool {
        matches!(self, Self::Remove { from, to } if (from..to).contains(&at))
    }

    fn relocate<T: Clone>(self, map: &BTreeMap<u32, T>) -> BTreeMap<u32, T> {
        map.iter()
            .filter(|(&at, _)| !self.removes(at))
            .map(|(&at, value)| (self.position(at, true), value.clone()))
            .collect()
    }
}

pub(super) struct SpliceDelta {
    chords: Vec<Change<Slot>>,
    sections: Vec<Change<u16>>,
    meters: Vec<Change<u16>>,
    modulations: Vec<Change<Modulation>>,
    tempos: Vec<Change<TempoChange>>,
    notes: Vec<(TrackId, Vec<Change<Note>>)>,
    anchors: Vec<Change<u32>>,
}

fn differences<T: Clone + PartialEq>(
    before: &BTreeMap<u32, T>,
    after: &BTreeMap<u32, T>,
) -> Vec<Change<T>> {
    before
        .keys()
        .chain(after.keys().filter(|key| !before.contains_key(key)))
        .filter_map(|&at| {
            let old = before.get(&at).cloned();
            let new = after.get(&at).cloned();
            (old != new).then_some((at, old, new))
        })
        .collect()
}

impl SpliceDelta {
    pub(super) fn apply(&self, editor: &mut Editor, forward: bool) {
        fn update<T: Clone>(map: &mut BTreeMap<u32, T>, changes: &[Change<T>], forward: bool) {
            for (at, old, new) in changes {
                if let Some(value) = if forward { new } else { old } {
                    map.insert(*at, value.clone());
                } else {
                    map.remove(at);
                }
            }
        }
        update(&mut editor.chords, &self.chords, forward);
        update(&mut editor.events[SECTION], &self.sections, forward);
        update(&mut editor.events[METER], &self.meters, forward);
        update(&mut editor.modulations, &self.modulations, forward);
        update(&mut editor.tempo_changes, &self.tempos, forward);
        for (id, changes) in &self.notes {
            let track = editor.tracks.get_mut(id).expect("track in history");
            update(&mut track.notes, changes, forward);
        }
        update(&mut editor.anchors, &self.anchors, forward);
        for &(_, old, new) in &self.anchors {
            if let Some(id) = if forward { new } else { old } {
                editor.next_anchor = editor.next_anchor.max(id + 1);
            }
        }
    }
}

impl Editor {
    pub(super) fn harmony_end(&self) -> u32 {
        let (&at, slot) = self.chords.last_key_value().expect("initial chord");
        at + slot.tail
    }

    fn block_end(&self, at: u32) -> Result<u32, String> {
        let slot = self.slot(at)?;
        Ok(self.next(at).map_or(at + slot.tail, |(next, _)| next))
    }

    pub(super) fn outline_positions(&self) -> std::collections::BTreeSet<u32> {
        [0, self.harmony_end()]
            .into_iter()
            .chain(self.chords.keys().copied())
            .chain(self.events[SECTION].keys().copied())
            .chain(self.events[METER].keys().copied())
            .chain(self.tempo_changes.keys().copied())
            .chain(self.all_notes().flat_map(|note| [note.start, note.end]))
            .collect()
    }

    pub(super) fn sync_anchors(&mut self, delta: &Delta) {
        let mut ensure = |at| {
            self.anchors.entry(at).or_insert_with(|| {
                let id = self.next_anchor;
                self.next_anchor += 1;
                id
            });
        };
        match delta {
            Delta::Chord(changes) => changes.iter().for_each(|(at, _, _)| ensure(*at)),
            Delta::Note(_, before, after) => {
                for note in before.iter().chain(after) {
                    ensure(note.start);
                    ensure(note.end);
                }
            }
            Delta::Notes(_, notes) => {
                for note in notes {
                    ensure(note.start);
                    ensure(note.end);
                }
            }
            Delta::NoteChanges(_, changes) => {
                for (before, after) in changes {
                    ensure(before.start);
                    ensure(before.end);
                    ensure(after.start);
                    ensure(after.end);
                }
            }
            Delta::Event(_, changes) => changes.iter().for_each(|(at, _, _)| ensure(*at)),
            Delta::Tempo(changes) => changes.iter().for_each(|(at, _, _)| ensure(*at)),
            Delta::InitialMeterAndPlaceholder(..) => {
                let positions = self.outline_positions();
                for at in positions {
                    self.anchors.entry(at).or_insert_with(|| {
                        let id = self.next_anchor;
                        self.next_anchor += 1;
                        id
                    });
                }
            }
            _ => {}
        }
    }

    pub(super) fn validate_structure(&mut self) -> Result<(), String> {
        if self.events[SECTION]
            .keys()
            .chain(self.events[METER].keys())
            .chain(self.tempo_changes.keys())
            .chain(self.modulations.keys())
            .any(|&at| at >= LIMIT)
        {
            return Err("An outline element exceeds the timeline.".into());
        }
        for &at in self.events[METER].keys() {
            self.validate_meter_position(at)?;
        }
        self.validate_chord_grid()?;
        if self.events[SECTION]
            .keys()
            .chain(self.tempo_changes.keys())
            .any(|at| !self.chords.contains_key(at))
        {
            return Err("Sections and tempo changes must start on a block.".into());
        }
        if self.tempo_changes.contains_key(&0) || self.modulations.contains_key(&0) {
            return Err("This edit moves a relative change to the initial key or tempo. Remove or relocate that change first.".into());
        }
        self.rebuild_keys(0);
        self.rebuild_tempos(0)
    }

    pub(super) fn remeter(&self, changes: Vec<Change<u16>>) -> Result<Delta, String> {
        let mut events = self.events.clone();
        for (at, _, value) in changes {
            if let Some(value) = value {
                self.validate_meter_position(at)?;
                events[METER].insert(at, value);
            } else {
                events[METER].remove(&at);
            }
        }
        let grid = |maps| {
            timeline::marks(maps, 0, LIMIT + 6)
                .into_iter()
                .map(|mark| mark.at)
                .collect::<Vec<_>>()
        };
        let before = grid(&self.events);
        // Place every meter at its chord's beat index before projecting any time positions.
        // A change closes the preceding bar even when that bar contains fewer beats.
        let mut meters = BTreeMap::new();
        let mut previous_index = 0;
        let mut previous_tick = 0;
        let mut previous_meter = timeline::DEFAULTS[METER];
        for (&at, &meter) in &events[METER] {
            let index = before
                .binary_search(&at)
                .map_err(|_| "A meter change requires a chord start on the beat grid.")?;
            let tick = previous_tick
                + (index - previous_index) as u32 * timeline::beat_length(previous_meter);
            if tick >= LIMIT {
                return Err("The meter change exceeds the timeline.".into());
            }
            meters.insert(tick, meter);
            previous_tick = tick;
            previous_index = index;
            previous_meter = meter;
        }
        events[METER] = meters;
        let after = grid(&events);
        let position = |at: u32| -> Result<u32, String> {
            let index = before.partition_point(|&beat| beat <= at) - 1;
            let new = *after
                .get(index)
                .ok_or("The new meter exceeds the timeline.")?;
            let old_step = before[index + 1] - before[index];
            let new_step = after.get(index + 1).copied().unwrap_or(new) - new;
            let offset = (at - before[index]) * new_step;
            if offset % old_step != 0 {
                return Err(format!("The new meter would place the boundary at sixteenth {at} between supported subdivisions."));
            }
            let new = new + offset / old_step;
            if new > LIMIT {
                return Err("The new meter exceeds the timeline.".into());
            }
            Ok(new)
        };
        let mut chords = BTreeMap::new();
        for (&at, &slot) in &self.chords {
            let start = position(at)?;
            let end = position(self.block_end(at)?)?;
            chords.insert(
                start,
                Slot {
                    tail: end - start,
                    ..slot
                },
            );
        }
        let mut sections = BTreeMap::new();
        for (&at, &section) in &self.events[SECTION] {
            sections.insert(position(at)?, section);
        }
        let mut tempos = BTreeMap::new();
        for (&at, &tempo) in &self.tempo_changes {
            tempos.insert(position(at)?, tempo);
        }
        let mut modulations = BTreeMap::new();
        for (&at, &modulation) in &self.modulations {
            modulations.insert(position(at)?, modulation);
        }
        let mut notes = Vec::new();
        let mut note_positions = std::collections::BTreeSet::new();
        for (&id, track) in &self.tracks {
            let mut mapped = BTreeMap::new();
            for note in track.notes.values() {
                note_positions.extend([note.start, note.end]);
                let start = position(note.start)?;
                let end = position(note.end)?;
                mapped.insert(
                    start,
                    Note {
                        start,
                        end,
                        ..note.clone()
                    },
                );
            }
            let changes = differences(&track.notes, &mapped);
            if !changes.is_empty() {
                notes.push((id, changes));
            }
        }
        let mut anchors = BTreeMap::new();
        for at in self.outline_positions() {
            // Meter-only boundaries are placed explicitly by the meter command.
            let material = at == 0
                || at == self.harmony_end()
                || self.chords.contains_key(&at)
                || self.events[SECTION].contains_key(&at)
                || self.tempo_changes.contains_key(&at)
                || note_positions.contains(&at);
            if material {
                anchors.insert(position(at)?, self.anchors[&at]);
            }
        }
        let mut next_id = self.next_anchor;
        for &at in events[METER].keys() {
            anchors.entry(at).or_insert_with(|| {
                let id = next_id;
                next_id += 1;
                id
            });
        }
        Ok(Delta::Splice(Box::new(SpliceDelta {
            chords: differences(&self.chords, &chords),
            sections: differences(&self.events[SECTION], &sections),
            meters: differences(&self.events[METER], &events[METER]),
            modulations: differences(&self.modulations, &modulations),
            tempos: differences(&self.tempo_changes, &tempos),
            notes,
            anchors: differences(&self.anchors, &anchors),
        })))
    }

    fn validate_meter_position(&self, at: u32) -> Result<(), String> {
        if !self.chords.contains_key(&at) {
            return Err("A meter change must start at a chord boundary.".into());
        }
        Ok(())
    }

    // At a boundary the right-hand context moves with the material that follows.
    fn insertion_meter(&self, at: u32) -> u16 {
        timeline::value(&self.events, METER, at.saturating_sub(1))
    }

    pub(super) fn splice_chord(
        &self,
        at: u32,
        requested_length: Option<u32>,
        allow_removal: bool,
    ) -> Result<Delta, String> {
        if at == 0 || (at != self.harmony_end() && !self.chords.contains_key(&at)) {
            return Err("Insert a chord at the end of a chord block.".into());
        }
        let length =
            requested_length.unwrap_or_else(|| timeline::beat_length(self.insertion_meter(at)));
        if length == 0 {
            return Err("A chord must last at least one tick.".into());
        }
        self.splice(
            Splice::Insert { at, length },
            Some((at, Slot::new(length))),
            None,
            None,
            allow_removal,
            true,
        )
    }

    pub(super) fn resize_chord_interval(
        &self,
        at: u32,
        delta: i8,
        allow: bool,
    ) -> Result<Delta, String> {
        let end = self.block_end(at)?;
        if delta >= 0 {
            let length = u32::from(delta as u8) * timeline::beat_length(self.insertion_meter(end));
            self.splice(
                Splice::Insert { at: end, length },
                None,
                None,
                None,
                allow,
                false,
            )
        } else {
            let from = timeline::marks(&self.events, at + 1, end - 1)
                .iter()
                .rev()
                .nth(usize::from(delta.unsigned_abs()) - 1)
                .map(|mark| mark.at)
                .ok_or("A chord must last at least one beat.")?;
            self.splice(
                Splice::Remove { from, to: end },
                None,
                None,
                None,
                allow,
                false,
            )
        }
    }

    pub(super) fn delete_chord_interval(
        &self,
        at: u32,
        keep: bool,
        allow: bool,
    ) -> Result<Delta, String> {
        let to = self.block_end(at)?;
        let transfer = if keep {
            let change = self
                .modulations
                .get(&at)
                .copied()
                .ok_or("There is no modulation on this chord.")?;
            if !self.chords.contains_key(&to) || self.modulations.contains_key(&to) {
                return Err("A following chord without a modulation is required.".into());
            }
            Some((at, change))
        } else {
            None
        };
        self.splice(
            Splice::Remove { from: at, to },
            None,
            transfer,
            Some(at),
            allow,
            false,
        )
    }

    pub(super) fn delete_chord_range(
        &self,
        first: u32,
        last: u32,
        allow: bool,
    ) -> Result<Delta, String> {
        if first >= last {
            return Err("Select at least two chord blocks to delete together.".into());
        }
        self.slot(first)?;
        let end = self.block_end(last)?;
        self.splice(
            Splice::Remove {
                from: first,
                to: end,
            },
            None,
            None,
            None,
            allow,
            false,
        )
    }

    fn splice(
        &self,
        splice: Splice,
        blank: Option<(u32, Slot)>,
        transfer: Option<(u32, Modulation)>,
        confirmed_modulation: Option<u32>,
        allow: bool,
        truncate_crossing_notes: bool,
    ) -> Result<Delta, String> {
        let end = splice.position(self.harmony_end(), true);
        let project_end = splice
            .position(self.end().max(self.harmony_end()), false)
            .max(end);
        if project_end > LIMIT {
            return Err("This edit exceeds the timeline.".into());
        }
        let mut chords = splice.relocate(&self.chords);
        let mut sections = splice.relocate(&self.events[SECTION]);
        if let (Splice::Insert { at: 0, length }, Some(&initial)) =
            (splice, self.events[SECTION].get(&0))
        {
            sections.remove(&length);
            sections.insert(0, initial);
        }
        let mut meters = splice.relocate(&self.events[METER]);
        // An explicit initial meter applies from the beginning even when inserting before bar 1.
        if let Some(&initial) = self.events[METER].get(&0) {
            if let Splice::Insert { at: 0, length } = splice {
                if length != 0 {
                    meters.remove(&length);
                }
            }
            meters.entry(0).or_insert(initial);
        }
        if let Splice::Remove { from, to } = splice {
            if to < self.harmony_end() {
                let surviving_meter = timeline::value(&self.events, METER, to);
                let incoming_meter = meters
                    .range(..=from)
                    .next_back()
                    .map_or(timeline::DEFAULTS[METER], |(_, &meter)| meter);
                if incoming_meter != surviving_meter {
                    meters.insert(from, surviving_meter);
                }
            }
        }
        let tempos = splice.relocate(&self.tempo_changes);
        let mut modulations = splice.relocate(&self.modulations);
        if let Some((at, change)) = transfer {
            modulations.insert(at, change);
        }
        if let Some((at, slot)) = blank {
            chords.insert(at, slot);
        }
        if chords.is_empty() {
            let meter = meters.get(&0).copied().unwrap_or(timeline::DEFAULTS[METER]);
            chords.insert(0, Slot::new(timeline::measure_length(meter)));
        }
        if end > 0 {
            let mut last = chords.last_entry().expect("initial chord");
            let tail = end
                .checked_sub(*last.key())
                .filter(|&length| length > 0)
                .ok_or("A chord must last at least one beat.")?;
            last.get_mut().tail = tail;
            last.get_mut().tail_offset = 0;
        }
        let mut notes = Vec::new();
        let mut note_positions = std::collections::BTreeSet::new();
        let mut removed_notes = 0;
        let mut shortened_notes = 0;
        for (&id, track) in &self.tracks {
            let mut mapped = BTreeMap::new();
            for note in track.notes.values() {
                let start = splice.position(note.start, true);
                let end = match splice {
                    Splice::Insert { at, .. }
                        if truncate_crossing_notes && note.start < at && note.end > at =>
                    {
                        at
                    }
                    _ => splice.position(note.end, false),
                };
                if end <= start {
                    removed_notes += 1;
                    continue;
                }
                if end - start < note.end - note.start {
                    shortened_notes += 1;
                }
                note_positions.extend([start, end]);
                mapped.insert(
                    start,
                    Note {
                        start,
                        end,
                        ..note.clone()
                    },
                );
            }
            let changes = differences(&track.notes, &mapped);
            if !changes.is_empty() {
                notes.push((id, changes));
            }
        }
        let removed_events = self.events[SECTION]
            .keys()
            .chain(self.events[METER].keys())
            .chain(self.tempo_changes.keys())
            .filter(|&&at| splice.removes(at))
            .count()
            // Single-block deletion confirms its modulation in a separate dialog.
            + self.modulations.keys()
                .filter(|&&at| splice.removes(at) && Some(at) != confirmed_modulation)
                .count();
        if !allow && (removed_notes + shortened_notes + removed_events > 0) {
            return Err(format!("Confirm removal: {removed_notes} notes removed, {shortened_notes} notes shortened, {removed_events} timeline events removed."));
        }
        let mut anchors = splice.relocate(&self.anchors);
        anchors.retain(|&at, _| at <= LIMIT);
        let mut next_id = self.next_anchor;
        let harmony_end = chords
            .last_key_value()
            .map(|(&at, slot)| at + slot.tail)
            .unwrap_or(0);
        for at in [0, harmony_end]
            .into_iter()
            .chain(chords.keys().copied())
            .chain(sections.keys().copied())
            .chain(meters.keys().copied())
            .chain(tempos.keys().copied())
            .chain(note_positions)
        {
            anchors.entry(at).or_insert_with(|| {
                let id = next_id;
                next_id += 1;
                id
            });
        }
        Ok(Delta::Splice(Box::new(SpliceDelta {
            chords: differences(&self.chords, &chords),
            sections: differences(&self.events[SECTION], &sections),
            meters: differences(&self.events[METER], &meters),
            modulations: differences(&self.modulations, &modulations),
            tempos: differences(&self.tempo_changes, &tempos),
            notes,
            anchors: differences(&self.anchors, &anchors),
        })))
    }
}
