use super::*;

const VERSION: u32 = 7;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u32,
    initial_key: u16,
    initial_tempo: u16,
    outline: Vec<Boundary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    section_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    melody: Option<Vec<NoteRecord>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tracks: Option<Vec<TrackRecord>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    track_order: Vec<TrackId>,
    #[serde(default, skip_serializing_if = "is_false")]
    accompaniment_muted: bool,
    #[serde(default = "default_volume")]
    accompaniment_volume: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackRecord {
    info: TrackInfo,
    notes: Vec<NoteRecord>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Boundary {
    id: u32,
    advance: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chord: Option<ChordRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    section: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meter: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modulation: Option<Modulation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tempo: Option<TempoChange>,
    #[serde(default, skip_serializing_if = "is_false")]
    harmony_end: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChordRecord {
    degree: Option<(usize, String)>,
    #[serde(default, skip_serializing_if = "is_zero_accidental")]
    accidental: i8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offset: Option<i8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tail_offset: Option<i8>,
    bass: Option<u8>,
}

fn is_zero_accidental(value: &i8) -> bool {
    *value == 0
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    boundary: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    offset: u32,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteRecord {
    #[serde(default)]
    id: Option<u32>,
    start: Position,
    end: Position,
    pitch: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pron: Option<String>,
}

impl Editor {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut positions = self.outline_positions().into_iter().peekable();
        let mut outline = Vec::with_capacity(positions.len());
        while let Some(at) = positions.next() {
            outline.push(Boundary {
                id: self.anchors[&at],
                advance: positions.peek().map_or(0, |&next| next - at),
                chord: self.chords.get(&at).map(|slot| ChordRecord {
                    degree: slot.degree.map(|d| (d.index, d.symbol.to_owned())),
                    accidental: slot.degree.map_or(0, |d| d.accidental),
                    offset: None,
                    tail_offset: (slot.tail_offset != 0).then_some(slot.tail_offset),
                    bass: slot.bass,
                }),
                section: self.events[SECTION].get(&at).copied(),
                meter: self.events[METER].get(&at).copied(),
                modulation: self.modulations.get(&at).copied(),
                tempo: self.tempo_changes.get(&at).copied(),
                harmony_end: at == self.harmony_end(),
            });
        }
        let position = |at| Position {
            boundary: self.anchors[&at],
            offset: 0,
        };
        let project = Project {
            version: VERSION,
            section_names: self.section_names.clone(),
            initial_key: self.initial_key,
            initial_tempo: self.initial_tempo,
            accompaniment_muted: self.accompaniment_muted,
            accompaniment_volume: self.accompaniment_volume,
            outline,
            melody: None,
            tracks: Some(
                self.track_order
                    .iter()
                    .filter_map(|id| self.tracks.get(id))
                    .map(|track| TrackRecord {
                        info: track.info.clone(),
                        notes: track
                            .notes
                            .values()
                            .map(|note| NoteRecord {
                                id: Some(note.id),
                                start: position(note.start),
                                end: position(note.end),
                                pitch: note.pitch,
                                pron: note.pron.clone(),
                            })
                            .collect(),
                    })
                    .collect(),
            ),
            track_order: self.track_order.clone(),
        };
        serde_json::to_vec_pretty(&project).map_err(|error| error.to_string())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let project: Project =
            serde_json::from_slice(bytes).map_err(|error| format!("Invalid project: {error}"))?;
        let legacy = project.version < 4;
        let requested_track_order = project.track_order;
        let version = project.version;
        let tracks = match (version, project.tracks, project.melody) {
            (3 | 4 | 5 | 6 | VERSION, Some(tracks), None) => tracks,
            (2, None, Some(notes)) => vec![TrackRecord {
                info: Track::initial().info,
                notes,
            }],
            _ => return Err("Unsupported project version or invalid track data.".into()),
        };
        if project.initial_key >= 24 {
            return Err("Invalid initial key.".into());
        }
        timeline::checked_bpm(i32::from(project.initial_tempo))?;
        tracks::validate_volume(project.accompaniment_volume)?;
        let mut editor = Self {
            initial_key: project.initial_key,
            initial_tempo: project.initial_tempo,
            accompaniment_muted: project.accompaniment_muted,
            accompaniment_volume: project.accompaniment_volume,
            ..Self::default()
        };
        if !project.section_names.is_empty() {
            let names = project.section_names;
            if names.len() > usize::from(u16::MAX) + 1
                || names.len() < timeline::SECTIONS.len()
                || !names.iter().all(|name| Self::valid_section_name(name))
                || !names
                    .iter()
                    .take(timeline::SECTIONS.len())
                    .map(String::as_str)
                    .eq(timeline::SECTIONS)
            {
                return Err("Invalid section names.".into());
            }
            editor.section_names = names;
        }
        editor.chords.clear();
        editor.anchors.clear();
        let mut locations = BTreeMap::new();
        let mut at: u32 = 0;
        let mut harmony_end = None;
        let count = project.outline.len();
        for (index, boundary) in project.outline.into_iter().enumerate() {
            if (index + 1 == count) != (boundary.advance == 0)
                || boundary.id > u32::MAX / 2
                || locations
                    .insert(boundary.id, (at, boundary.advance))
                    .is_some()
            {
                return Err("Invalid outline boundary.".into());
            }
            editor.anchors.insert(at, boundary.id);
            editor.next_anchor = editor.next_anchor.max(boundary.id + 1);
            let mut event = boundary.chord.is_some();
            if let Some(record) = boundary.chord {
                let degree = if let Some((index, symbol)) = record.degree {
                    let symbol = GROUPS
                        .iter()
                        .flat_map(|group| group.iter().copied())
                        .find(|candidate| *candidate == symbol)
                        .ok_or("Invalid chord symbol.")?;
                    if index >= SCALE.len() || !(-1..=1).contains(&record.accidental) {
                        return Err("Invalid chord degree.".into());
                    }
                    Some(Degree {
                        index,
                        accidental: record.accidental,
                        symbol,
                    })
                } else {
                    None
                };
                let tail_offset = record.tail_offset.unwrap_or(0);
                let limit = -CHORD_TAIL_LIMIT..=CHORD_TAIL_LIMIT;
                let bass_limit = if version < 7 { 7 } else { 24 };
                if record.bass.is_some_and(|bass| bass >= bass_limit)
                    || !limit.contains(&tail_offset)
                    || record.offset.is_some_and(|offset| !limit.contains(&offset))
                {
                    return Err("Invalid chord data.".into());
                }
                if let Some(offset) = record.offset.filter(|&offset| offset != 0) {
                    let mut previous = editor
                        .chords
                        .last_entry()
                        .ok_or("The first chord must sound at the start of the outline.")?;
                    previous.get_mut().tail_offset = offset;
                }
                editor.chords.insert(
                    at,
                    Slot {
                        degree,
                        tail_offset,
                        bass: record.bass,
                        tail: 0,
                    },
                );
            }
            for (lane, value) in [(SECTION, boundary.section), (METER, boundary.meter)] {
                if let Some(value) = value {
                    if (lane == SECTION && usize::from(value) >= editor.section_names.len())
                        || (lane != SECTION && !timeline::valid(lane, value))
                    {
                        return Err("Invalid section or meter.".into());
                    }
                    editor.events[lane].insert(at, value);
                    event = true;
                }
            }
            if let Some(change) = boundary.modulation {
                if !change.valid() || !editor.chords.contains_key(&at) {
                    return Err("A modulation requires a chord boundary.".into());
                }
                editor.modulations.insert(at, change);
                event = true;
            }
            if let Some(change) = boundary.tempo {
                editor.tempo_changes.insert(at, change);
                event = true;
            }
            if boundary.harmony_end && harmony_end.replace(at).is_some() {
                return Err("Multiple harmony end boundaries.".into());
            }
            if at == LIMIT && event {
                return Err("An outline element exceeds the timeline.".into());
            }
            at = at
                .checked_add(boundary.advance)
                .filter(|&next| next <= LIMIT)
                .ok_or("Outline exceeds the timeline.")?;
        }
        let end = harmony_end.ok_or("Missing harmony end boundary.")?;
        if !editor.chords.contains_key(&0) {
            return Err("The first chord must start at zero.".into());
        }
        let mut last = editor.chords.last_entry().expect("initial chord");
        last.get_mut().tail = end
            .checked_sub(*last.key())
            .filter(|&length| length > 0)
            .ok_or("Invalid harmony end boundary.")?;
        last.get_mut().tail_offset = 0;

        let resolve = |position: Position| {
            let (start, advance) = locations
                .get(&position.boundary)
                .copied()
                .ok_or("Unknown note boundary.")?;
            if position.offset > 0 && position.offset >= advance {
                return Err("Invalid note offset.");
            }
            Ok(start + position.offset)
        };
        editor.tracks.clear();
        editor.track_order.clear();
        let mut note_ids = std::collections::BTreeSet::new();
        let mut serialized_track_order = Vec::with_capacity(tracks.len());
        for TrackRecord { info, notes } in tracks {
            tracks::validate_volume(info.volume)?;
            editor.validate_track_name(&info.name, None)?;
            if info.id == 0 || info.id == TrackId::MAX || editor.tracks.contains_key(&info.id) {
                return Err("Invalid track ID.".into());
            }
            if let Some(instrument) = &info.instrument {
                instrument.validate()?;
            }
            let track_id = info.id;
            let mut track = Track::empty(info);
            for note in notes {
                let id = if legacy {
                    editor.next_note
                } else {
                    note.id.ok_or("Missing note ID.")?
                };
                if id == 0 || id == u32::MAX || !note_ids.insert(id) {
                    return Err("Invalid or duplicate note ID.".into());
                }
                editor.next_note = editor.next_note.max(id + 1);
                let start = resolve(note.start)?;
                let end = resolve(note.end)?;
                let pron = note
                    .pron
                    .as_deref()
                    .map(super::pronunciation::validate)
                    .transpose()?;
                if end <= start
                    || note.pitch > 127
                    || track
                        .notes
                        .insert(
                            start,
                            Note {
                                id,
                                start,
                                end,
                                pitch: note.pitch,
                                pron,
                            },
                        )
                        .is_some()
                {
                    return Err("Invalid melody notes.".into());
                }
            }
            let mut end = 0;
            for note in track.notes.values() {
                if note.start < end {
                    return Err("Melody notes overlap.".into());
                }
                end = note.end;
            }
            editor.tracks.insert(track_id, track);
            serialized_track_order.push(track_id);
        }
        if requested_track_order.is_empty() {
            editor.track_order = serialized_track_order;
        } else {
            let order_is_valid = requested_track_order.len() == editor.tracks.len()
                && requested_track_order
                    .iter()
                    .copied()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    == editor.tracks.len()
                && requested_track_order
                    .iter()
                    .all(|id| editor.tracks.contains_key(id));
            if !order_is_valid {
                return Err("Invalid track order.".into());
            }
            editor.track_order = requested_track_order;
        }
        editor.next_track = editor
            .tracks
            .last_key_value()
            .ok_or("The project has no editable track.")?
            .0
            + 1;
        for at in editor.outline_positions() {
            if let std::collections::btree_map::Entry::Vacant(entry) = editor.anchors.entry(at) {
                entry.insert(editor.next_anchor);
                editor.next_anchor += 1;
            }
        }
        editor.validate_structure()?;
        editor.rebuild_keys(0);
        // Earlier projects stored minor degrees relative to the natural minor scale.
        // Chromatic degree spelling uses major-scale intervals, as in ScoreHack.
        if version < 5 {
            let minor_chords = editor
                .chords
                .keys()
                .copied()
                .filter(|&at| editor.key_at(at).1 >= 12)
                .collect::<Vec<_>>();
            for at in minor_chords {
                if let Some(degree) = editor
                    .chords
                    .get_mut(&at)
                    .and_then(|slot| slot.degree.as_mut())
                {
                    degree.accidental = (i16::from(MINOR_SCALE[degree.index])
                        - i16::from(SCALE[degree.index]))
                        as i8;
                }
            }
        }
        if version < 7 {
            let old_basses = editor
                .chords
                .iter()
                .filter_map(|(&at, slot)| slot.bass.map(|index| (at, index)))
                .collect::<Vec<_>>();
            for (at, index) in old_basses {
                let key = editor.key_at(at).1;
                let scale = if key >= 12 { MINOR_SCALE } else { SCALE };
                let pitch = ((key % 12) as u8 + scale[index as usize]) % 12;
                editor.chords.get_mut(&at).unwrap().bass = Some(pitch * 2);
            }
        }
        Ok(editor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_section_names_survive_moves_history_and_project_round_trip() {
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
            .edit(Edit::SetEvent {
                at: 16,
                lane: SECTION,
                value: 1,
            })
            .unwrap();
        editor
            .edit(Edit::SetSectionName {
                at: 16,
                name: "Verse B 2".into(),
            })
            .unwrap();
        assert_eq!(
            editor.view(0, 32, 16).unwrap().context[SECTION].label,
            "Verse B 2"
        );
        assert!(editor
            .edit(Edit::SetSectionName {
                at: 16,
                name: "歌".into()
            })
            .is_err());
        editor
            .edit(Edit::MoveEvent {
                at: 16,
                lane: SECTION,
                to: 32,
            })
            .unwrap();
        let bytes = editor.encode().unwrap();
        let restored = Editor::decode(&bytes).unwrap();
        assert_eq!(
            restored.view(0, 40, 32).unwrap().context[SECTION].label,
            "Verse B 2"
        );
        editor.edit(Edit::Undo).unwrap();
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(
            editor.view(0, 32, 16).unwrap().context[SECTION].label,
            "Verse"
        );
        editor.edit(Edit::Redo).unwrap();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: Some(16),
                allow_removal: false,
            })
            .unwrap();
        assert_eq!(
            editor.view(0, 48, 32).unwrap().context[SECTION].label,
            "Verse B 2"
        );
    }

    #[test]
    fn version_four_minor_degrees_keep_their_pitch_when_loaded() {
        let mut editor = Editor::default();
        editor.edit(Edit::SetInitialKey { value: 12 }).unwrap();
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 2,
                seventh: false,
            })
            .unwrap();
        let mut data: serde_json::Value =
            serde_json::from_slice(&editor.encode().unwrap()).unwrap();
        data["version"] = 4.into();
        data["outline"][0]["chord"]
            .as_object_mut()
            .unwrap()
            .remove("accidental");
        let restored = Editor::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(restored.view(0, 16, 0).unwrap().chords[0].resolved, "E♭");
        assert_eq!(restored.encode().unwrap(), editor.encode().unwrap());
    }

    #[test]
    fn project_round_trip_preserves_relative_events_and_performance() {
        let mut editor = Editor::default();
        for edit in [
            Edit::SetDegree {
                at: 0,
                index: 3,
                seventh: true,
            },
            Edit::InsertChord {
                at: 16,
                length: None,
                allow_removal: false,
            },
            Edit::SetEvent {
                at: 16,
                lane: METER,
                value: 3,
            },
            Edit::SetModulation {
                at: 16,
                modulation: Modulation::Fifths { amount: 1 },
            },
            Edit::SetDegree {
                at: 16,
                index: 0,
                seventh: false,
            },
            Edit::OffsetChordTail { at: 0, delta: -1 },
            Edit::SetBass {
                at: 16,
                index: Some(2),
            },
            Edit::SetEvent {
                at: 16,
                lane: SECTION,
                value: 3,
            },
            Edit::SetTempoChange {
                at: 16,
                change: TempoChange::Addition { amount: 12 },
            },
            Edit::InsertNote {
                at: 14,
                length: 4,
                pitch: 64,
            },
        ] {
            editor.edit(edit).unwrap();
        }
        let end = editor.harmony_end();
        editor
            .edit(Edit::InsertChord {
                at: end,
                length: None,
                allow_removal: false,
            })
            .unwrap();
        editor
            .edit(Edit::SetTempoChange {
                at: end,
                change: TempoChange::Rate { percent: 75 },
            })
            .unwrap();
        let encoded = editor.encode().unwrap();
        let mut decoded = Editor::decode(&encoded).unwrap();
        assert_eq!(decoded.encode().unwrap(), encoded);
        assert!(decoded.undo.is_empty());
        decoded.edit(Edit::SetInitialKey { value: 2 }).unwrap();
        decoded.edit(Edit::SetInitialTempo { value: 120 }).unwrap();
        let view = decoded.view(0, 32, 16).unwrap();
        assert_eq!(view.chords[1].resolved, "A/E♭");
        assert_eq!(
            decoded.preview().tempos,
            vec![(0, 120), (16, 132), (end, 99)]
        );
    }

    #[test]
    fn rejects_damaged_project_before_it_can_replace_editor() {
        let mut data: serde_json::Value =
            serde_json::from_slice(&Editor::default().encode().unwrap()).unwrap();
        data["outline"][0]["modulation"] = serde_json::json!({"method": "parallel"});
        assert!(Editor::decode(&serde_json::to_vec(&data).unwrap()).is_err());
        assert!(Editor::decode(b"not a project").is_err());
    }

    #[test]
    fn rejects_projects_with_notes_past_the_harmony_end() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertNote {
                at: 14,
                length: 2,
                pitch: 65,
            })
            .unwrap();
        let mut data: serde_json::Value =
            serde_json::from_slice(&editor.encode().unwrap()).unwrap();
        let outline = data["outline"].as_array_mut().unwrap();
        outline.last_mut().unwrap()["advance"] = 1.into();
        let outside_id = editor.next_anchor;
        outline.push(serde_json::json!({ "id": outside_id, "advance": 0 }));
        data["tracks"][0]["notes"][0]["end"]["boundary"] = outside_id.into();
        let result = Editor::decode(&serde_json::to_vec(&data).unwrap());
        assert!(matches!(result, Err(message) if message == NOTE_OUTSIDE_OUTLINE));
    }

    #[test]
    fn loading_a_project_clears_the_old_final_tail_offset() {
        let mut data: serde_json::Value =
            serde_json::from_slice(&Editor::default().encode().unwrap()).unwrap();
        data["outline"][0]["chord"]["tail_offset"] = 2.into();
        let editor = Editor::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(editor.slot(0).unwrap().tail_offset, 0);
        assert_eq!(editor.view(0, 24, 0).unwrap().outline_end, 16);
    }

    #[test]
    fn reads_version_three_tracks_without_note_ids() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertNote {
                at: 4,
                length: 2,
                pitch: 62,
            })
            .unwrap();
        editor
            .edit(Edit::AddMidiTrack {
                name: "lead".into(),
                method: MidiMethod::Vocal,
                instrument: None,
            })
            .unwrap();
        editor
            .edit_on_track(
                Edit::InsertNote {
                    at: 4,
                    length: 2,
                    pitch: 65,
                },
                FIRST_TRACK + 1,
            )
            .unwrap();
        let version_four = editor.encode().unwrap();
        let mut data: serde_json::Value = serde_json::from_slice(&version_four).unwrap();
        data["version"] = 3.into();
        for track in data["tracks"].as_array_mut().unwrap() {
            track["notes"][0].as_object_mut().unwrap().remove("id");
        }
        let migrated = Editor::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(migrated.encode().unwrap(), version_four);
    }

    #[test]
    fn reads_version_two_melody_into_default_track() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertNote {
                at: 4,
                length: 2,
                pitch: 62,
            })
            .unwrap();
        let mut data: serde_json::Value =
            serde_json::from_slice(&editor.encode().unwrap()).unwrap();
        data["version"] = 2.into();
        let mut tracks = data.as_object_mut().unwrap().remove("tracks").unwrap();
        tracks[0]["notes"][0].as_object_mut().unwrap().remove("id");
        data["melody"] = tracks[0]["notes"].take();
        let migrated = Editor::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(migrated.tracks[&FIRST_TRACK].info.name, "Melody");
        assert_eq!(migrated.preview().tracks[0].notes[0].pitch, 62);
        assert_eq!(migrated.encode().unwrap(), editor.encode().unwrap());
    }
}
