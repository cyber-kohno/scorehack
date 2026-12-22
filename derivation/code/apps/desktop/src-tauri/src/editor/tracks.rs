use super::*;
use std::sync::OnceLock;

pub type TrackId = u32;
pub(super) const ACCOMPANIMENT: TrackId = 0;
pub(super) const FIRST_TRACK: TrackId = 1;
const VOLUME_STEP: u8 = 5;

pub(super) fn default_volume() -> u8 {
    80
}

pub(super) fn validate_volume(volume: u8) -> Result<(), String> {
    if volume > 100 || volume % VOLUME_STEP != 0 {
        return Err("Volume must be between 0 and 100 in steps of 5.".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MidiMethod {
    Vocal,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Instrument {
    Soundfont { name: String },
}

impl Instrument {
    pub(super) fn parse(name: String) -> Result<Self, String> {
        let instrument = Self::Soundfont { name };
        instrument.validate()?;
        Ok(instrument)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        static NAMES: OnceLock<Vec<String>> = OnceLock::new();
        let names = NAMES.get_or_init(|| {
            serde_json::from_str(include_str!("soundfont-names.json"))
                .expect("valid built-in SoundFont catalog")
        });
        match self {
            Self::Soundfont { name } if names.contains(name) => Ok(()),
            Self::Soundfont { name } => Err(format!("Unknown SoundFont instrument \"{name}\".")),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrackInfo {
    pub id: TrackId,
    pub name: String,
    pub method: MidiMethod,
    pub instrument: Option<Instrument>,
    #[serde(default = "default_volume")]
    pub volume: u8,
    #[serde(default, skip_serializing_if = "is_unmuted")]
    pub muted: bool,
}

pub(super) fn is_unmuted(muted: &bool) -> bool {
    !muted
}

pub(super) struct Track {
    pub info: TrackInfo,
    pub notes: BTreeMap<u32, Note>,
}

impl Track {
    pub(super) fn empty(info: TrackInfo) -> Self {
        Self {
            info,
            notes: BTreeMap::new(),
        }
    }

    pub(super) fn initial() -> Self {
        Self::empty(TrackInfo {
            id: FIRST_TRACK,
            name: "Melody".into(),
            method: MidiMethod::Vocal,
            instrument: Some(Instrument::Soundfont {
                name: "flute".into(),
            }),
            volume: default_volume(),
            muted: false,
        })
    }
}

impl Editor {
    pub(super) fn adjust_track_volume(
        &self,
        id: TrackId,
        direction: i8,
    ) -> Result<Option<Delta>, String> {
        let before = if id == ACCOMPANIMENT {
            self.accompaniment_volume
        } else {
            self.tracks
                .get(&id)
                .ok_or("Track no longer exists.")?
                .info
                .volume
        };
        let after = match direction {
            -1 => before.saturating_sub(VOLUME_STEP),
            1 => (before + VOLUME_STEP).min(100),
            _ => return Err("Invalid volume direction.".into()),
        };
        Ok((before != after).then_some(Delta::TrackVolume { id, before, after }))
    }

    pub(super) fn resolve_track(&self, id: TrackId) -> TrackId {
        *self
            .tracks
            .range(id..)
            .next()
            .or_else(|| self.tracks.last_key_value())
            .expect("editable track")
            .0
    }

    pub(super) fn toggle_track_mute(&self, id: TrackId) -> Result<Delta, String> {
        let muted = if id == ACCOMPANIMENT {
            self.accompaniment_muted
        } else {
            self.tracks
                .get(&id)
                .ok_or("Track no longer exists.")?
                .info
                .muted
        };
        Ok(Delta::TrackMute { id, muted: !muted })
    }

    pub(super) fn toggle_track_solo(&mut self, id: TrackId) -> Result<(), String> {
        if !self.tracks.contains_key(&id) {
            return Err("Select an editable track to solo.".into());
        }
        self.solo_track = (self.solo_track != Some(id)).then_some(id);
        Ok(())
    }

    pub(super) fn delete_track(&self, id: TrackId) -> Result<Delta, String> {
        if !self.tracks.contains_key(&id) {
            return Err("Select an editable track to delete.".into());
        }
        if self.tracks.len() == 1 {
            return Err("Keep at least one editable track.".into());
        }
        let position = self
            .track_order
            .iter()
            .position(|&track_id| track_id == id)
            .ok_or("Track order is inconsistent.")?;
        Ok(Delta::DeleteTrack {
            id,
            position,
            removed: None,
        })
    }

    pub(super) fn move_track(&self, id: TrackId, direction: i8) -> Result<Option<Delta>, String> {
        if !self.tracks.contains_key(&id) {
            return Err("Track no longer exists.".into());
        }
        if !matches!(direction, -1 | 1) {
            return Err("Invalid track direction.".into());
        }
        let mut after = self.track_order.clone();
        let position = after
            .iter()
            .position(|&track_id| track_id == id)
            .ok_or("Track order is inconsistent.")?;
        let target = position as isize + isize::from(direction);
        if !(0..after.len() as isize).contains(&target) {
            return Ok(None);
        }
        after.swap(position, target as usize);
        Ok(Some(Delta::TrackOrder {
            before: self.track_order.clone(),
            after,
        }))
    }

    pub(super) fn take_track(&mut self, id: TrackId) -> Track {
        self.track_order.retain(|&track_id| track_id != id);
        if self.solo_track == Some(id) {
            self.solo_track = None;
        }
        self.tracks.remove(&id).expect("track in history")
    }

    pub(super) fn all_notes(&self) -> impl Iterator<Item = &Note> {
        self.tracks.values().flat_map(|track| track.notes.values())
    }

    fn track_by_name(&self, name: &str) -> Result<&Track, String> {
        self.tracks
            .values()
            .find(|track| track.info.name == name)
            .ok_or_else(|| format!("Track \"{name}\" was not found."))
    }

    pub(super) fn validate_track_name(
        &self,
        name: &str,
        except: Option<TrackId>,
    ) -> Result<(), String> {
        if name.is_empty()
            || name.len() > 48
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err("Track names must be 1–48 ASCII letters, digits, or underscores.".into());
        }
        if name == "Accompaniment"
            || self
                .tracks
                .values()
                .any(|track| Some(track.info.id) != except && track.info.name == name)
        {
            return Err(format!("Track name \"{name}\" is already in use."));
        }
        Ok(())
    }

    pub(super) fn add_midi_track(
        &self,
        name: String,
        method: MidiMethod,
        instrument: Option<String>,
    ) -> Result<Delta, String> {
        self.validate_track_name(&name, None)?;
        if self.next_track == TrackId::MAX {
            return Err("No more track IDs are available.".into());
        }
        Ok(Delta::AddTrack(TrackInfo {
            id: self.next_track,
            name,
            method,
            instrument: instrument.map(Instrument::parse).transpose()?,
            volume: default_volume(),
            muted: false,
        }))
    }

    pub(super) fn rename_track(
        &self,
        name: String,
        new_name: String,
    ) -> Result<Option<Delta>, String> {
        let before = &self.track_by_name(&name)?.info;
        self.validate_track_name(&new_name, Some(before.id))?;
        Ok((name != new_name).then(|| Delta::TrackInfo {
            before: before.clone(),
            after: TrackInfo {
                name: new_name,
                ..before.clone()
            },
        }))
    }

    pub(super) fn set_track_instrument(
        &self,
        name: String,
        instrument: Option<String>,
    ) -> Result<Option<Delta>, String> {
        let before = &self.track_by_name(&name)?.info;
        let instrument = instrument.map(Instrument::parse).transpose()?;
        Ok((instrument != before.instrument).then(|| Delta::TrackInfo {
            before: before.clone(),
            after: TrackInfo {
                instrument,
                ..before.clone()
            },
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(editor: &mut Editor, name: &str, instrument: Option<&str>) -> Result<(), String> {
        editor.edit(Edit::AddMidiTrack {
            name: name.into(),
            method: MidiMethod::Vocal,
            instrument: instrument.map(str::to_owned),
        })
    }

    #[test]
    fn track_commands_validate_and_preserve_identity_through_history_and_save() {
        let mut editor = Editor::default();
        let initial = editor.encode().unwrap();
        assert!(add(&mut editor, "Melody", None).is_err());
        assert!(add(&mut editor, "bad-name", None).is_err());
        assert!(add(&mut editor, "vo1", Some("missing_instrument")).is_err());
        assert_eq!(editor.encode().unwrap(), initial);
        assert!(editor.undo.is_empty());
        add(&mut editor, "vo1", None).unwrap();
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), initial);
        editor.edit(Edit::Redo).unwrap();
        let id = FIRST_TRACK + 1;
        editor
            .edit_on_track(
                Edit::InsertNote {
                    at: 4,
                    length: 2,
                    pitch: 66,
                },
                id,
            )
            .unwrap();
        assert_eq!(editor.preview().tracks.len(), 1);
        editor
            .edit(Edit::SetTrackInstrument {
                name: "vo1".into(),
                instrument: Some("cello".into()),
            })
            .unwrap();
        assert_eq!(editor.preview().tracks[1].notes[0].pitch, 66);
        assert!(editor
            .edit(Edit::RenameTrack {
                name: "vo1".into(),
                new_name: "Melody".into()
            })
            .is_err());
        editor
            .edit(Edit::RenameTrack {
                name: "vo1".into(),
                new_name: "lead_1".into(),
            })
            .unwrap();
        editor
            .edit(Edit::SetTrackInstrument {
                name: "lead_1".into(),
                instrument: None,
            })
            .unwrap();
        assert_eq!(editor.preview().tracks.len(), 1);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.preview().tracks.len(), 2);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.tracks[&id].info.name, "vo1");
        editor.edit(Edit::Redo).unwrap();
        let bytes = editor.encode().unwrap();
        let recovered = Editor::decode(&bytes).unwrap();
        assert_eq!(recovered.encode().unwrap(), bytes);
        let view = recovered.view_track(0, 16, 4, id).unwrap();
        assert_eq!(view.tracks[1].name, "lead_1");
        assert_eq!(view.notes[0].note.pitch, 66);
        assert!(recovered
            .view_track(0, 16, 4, FIRST_TRACK)
            .unwrap()
            .notes
            .is_empty());
    }

    #[test]
    fn track_volume_steps_clamp_and_round_trip_independently() {
        let mut editor = Editor::default();
        add(&mut editor, "harmony", Some("flute")).unwrap();
        let harmony = FIRST_TRACK + 1;
        assert_eq!(editor.preview().tracks[1].volume, 80);

        for _ in 0..5 {
            editor
                .edit(Edit::AdjustTrackVolume {
                    id: harmony,
                    direction: 1,
                })
                .unwrap();
        }
        assert_eq!(editor.preview().tracks[1].volume, 100);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.preview().tracks[1].volume, 95);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.preview().tracks[1].volume, 100);

        for _ in 0..17 {
            editor
                .edit(Edit::AdjustTrackVolume {
                    id: ACCOMPANIMENT,
                    direction: -1,
                })
                .unwrap();
        }
        let restored = Editor::decode(&editor.encode().unwrap()).unwrap();
        let preview = restored.preview();
        assert_eq!(preview.accompaniment_volume, 0);
        assert_eq!(preview.tracks[0].volume, 80);
        assert_eq!(preview.tracks[1].volume, 100);
    }

    #[test]
    fn track_order_moves_with_history_and_survives_project_round_trip() {
        let mut editor = Editor::default();
        add(&mut editor, "second", None).unwrap();
        add(&mut editor, "third", None).unwrap();
        let second = FIRST_TRACK + 1;
        let third = FIRST_TRACK + 2;

        editor
            .edit(Edit::MoveTrack {
                id: third,
                direction: -1,
            })
            .unwrap();
        assert_eq!(editor.track_order, [FIRST_TRACK, third, second]);
        assert_eq!(
            editor
                .view_track(0, 16, 0, FIRST_TRACK)
                .unwrap()
                .tracks
                .iter()
                .map(|track| track.name.as_str())
                .collect::<Vec<_>>(),
            ["Melody", "third", "second"]
        );

        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.track_order, [FIRST_TRACK, second, third]);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.track_order, [FIRST_TRACK, third, second]);

        let saved = editor.encode().unwrap();
        let mut recovered = Editor::decode(&saved).unwrap();
        assert_eq!(recovered.track_order, [FIRST_TRACK, third, second]);

        recovered.edit(Edit::DeleteTrack { id: third }).unwrap();
        assert_eq!(recovered.track_order, [FIRST_TRACK, second]);
        recovered.edit(Edit::Undo).unwrap();
        assert_eq!(recovered.track_order, [FIRST_TRACK, third, second]);
    }

    #[test]
    fn outline_splice_moves_independent_notes_on_audible_and_silent_tracks() {
        let mut editor = Editor::default();
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,
                allow_removal: false,
            })
            .unwrap();
        add(&mut editor, "vo1", None).unwrap();
        let second = FIRST_TRACK + 1;
        for (id, pitch) in [(FIRST_TRACK, 64), (second, 70)] {
            editor
                .edit_on_track(
                    Edit::InsertNote {
                        at: 16,
                        length: 2,
                        pitch,
                    },
                    id,
                )
                .unwrap();
        }
        editor
            .edit(Edit::InsertChord {
                at: 16,
                length: None,
                allow_removal: false,
            })
            .unwrap();
        for (id, pitch) in [(FIRST_TRACK, 64), (second, 70)] {
            assert_eq!(editor.note_at(id, 20).unwrap().pitch, pitch);
        }
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.note_at(second, 16).unwrap().pitch, 70);
        editor
            .edit(Edit::DeleteChord {
                at: 0,
                keep_modulation: false,
                allow_removal: true,
            })
            .unwrap();
        assert_eq!(editor.note_at(second, 0).unwrap().pitch, 70);
    }

    #[test]
    fn mute_is_saved_and_solo_filters_only_the_current_preview() {
        let mut editor = Editor::default();
        add(&mut editor, "lead", Some("cello")).unwrap();
        let second = FIRST_TRACK + 1;
        for (id, pitch) in [(FIRST_TRACK, 64), (second, 70)] {
            editor
                .edit_on_track(
                    Edit::InsertNote {
                        at: 0,
                        length: 2,
                        pitch,
                    },
                    id,
                )
                .unwrap();
        }
        editor
            .edit(Edit::SetDegree {
                at: 0,
                index: 0,
                seventh: false,
            })
            .unwrap();
        assert_eq!(editor.preview().tracks.len(), 2);
        assert!(!editor.preview().bass.is_empty());

        editor
            .edit(Edit::ToggleTrackSolo { id: FIRST_TRACK })
            .unwrap();
        assert_eq!(editor.preview().tracks[0].notes[0].pitch, 64);
        editor.edit(Edit::ToggleTrackSolo { id: second }).unwrap();
        let preview = editor.preview();
        assert_eq!(preview.tracks.len(), 1);
        assert_eq!(preview.tracks[0].notes[0].pitch, 70);
        assert!(preview.keys.is_empty() && preview.bass.is_empty());
        assert!(editor
            .edit(Edit::ToggleTrackSolo { id: ACCOMPANIMENT })
            .is_err());

        editor.edit(Edit::ToggleTrackMute { id: second }).unwrap();
        assert!(editor.preview().tracks.is_empty());
        assert!(editor.tracks[&second].info.muted);
        editor.edit(Edit::ToggleTrackSolo { id: second }).unwrap();
        assert_eq!(editor.preview().tracks[0].notes[0].pitch, 64);
        assert!(!editor.preview().bass.is_empty());

        editor
            .edit(Edit::ToggleTrackMute { id: ACCOMPANIMENT })
            .unwrap();
        editor
            .edit(Edit::ToggleTrackSolo { id: FIRST_TRACK })
            .unwrap();
        let loaded = Editor::decode(&editor.encode().unwrap()).unwrap();
        assert_eq!(loaded.solo_track, None);
        assert!(loaded.accompaniment_muted && loaded.tracks[&second].info.muted);
        assert!(loaded.preview().bass.is_empty());
        assert_eq!(loaded.preview().tracks.len(), 1);
        editor.edit(Edit::Undo).unwrap();
        assert!(!editor.accompaniment_muted);
        editor.edit(Edit::Undo).unwrap();
        assert!(!editor.tracks[&second].info.muted);
    }

    #[test]
    fn deleting_the_initial_track_can_be_saved_and_undone_with_all_its_data() {
        let mut editor = Editor::default();
        assert!(editor.edit(Edit::DeleteTrack { id: FIRST_TRACK }).is_err());
        assert!(editor
            .edit(Edit::DeleteTrack { id: ACCOMPANIMENT })
            .is_err());
        add(&mut editor, "lead", Some("cello")).unwrap();
        let second = FIRST_TRACK + 1;
        editor
            .edit(Edit::InsertNote {
                at: 7,
                length: 3,
                pitch: 69,
            })
            .unwrap();
        editor
            .edit(Edit::ToggleTrackMute { id: FIRST_TRACK })
            .unwrap();
        let before = editor.encode().unwrap();
        editor
            .edit(Edit::ToggleTrackSolo { id: FIRST_TRACK })
            .unwrap();
        editor.edit(Edit::DeleteTrack { id: FIRST_TRACK }).unwrap();
        assert_eq!(editor.solo_track, None);
        let remaining = editor.view_track(0, 32, 7, FIRST_TRACK).unwrap();
        assert_eq!(remaining.track_id, second);
        assert_eq!(remaining.tracks.len(), 1);
        assert!(remaining.notes.is_empty());
        let after = editor.encode().unwrap();
        assert_eq!(Editor::decode(&after).unwrap().encode().unwrap(), after);
        assert!(editor.edit(Edit::DeleteTrack { id: second }).is_err());

        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
        assert_eq!(editor.note_at(FIRST_TRACK, 7).unwrap().pitch, 69);
        assert_eq!(editor.solo_track, None);
        editor.edit(Edit::Redo).unwrap();
        assert_eq!(editor.encode().unwrap(), after);
        editor.edit(Edit::Undo).unwrap();
        assert_eq!(editor.encode().unwrap(), before);
    }
}
