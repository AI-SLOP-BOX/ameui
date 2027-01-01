//! MIDI 1.0 message parser & BPM/PPQN beat-clock converter (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiMessage {
    NoteOff {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    PitchBend {
        channel: u8,
        value_14bit: u16,
    },
    ClockTick,
    Start,
    Continue,
    Stop,
}

/// Parses a raw 1..=3 byte MIDI 1.0 message.
pub fn parse_midi_bytes(bytes: &[u8]) -> Option<MidiMessage> {
    let &status = bytes.first()?;
    match status {
        0xF8 => return (bytes.len() == 1).then_some(MidiMessage::ClockTick),
        0xFA => return (bytes.len() == 1).then_some(MidiMessage::Start),
        0xFB => return (bytes.len() == 1).then_some(MidiMessage::Continue),
        0xFC => return (bytes.len() == 1).then_some(MidiMessage::Stop),
        _ => {}
    }
    let kind = status & 0xF0;
    let channel = status & 0x0F;
    if bytes.len() != 3 {
        return None;
    }
    let d1 = *bytes.get(1)?;
    let d2 = *bytes.get(2)?;
    if (d1 & 0x80) != 0 || (d2 & 0x80) != 0 {
        return None;
    }
    match kind {
        0x80 => Some(MidiMessage::NoteOff {
            channel,
            note: d1,
            velocity: d2,
        }),
        0x90 => {
            if d2 == 0 {
                Some(MidiMessage::NoteOff {
                    channel,
                    note: d1,
                    velocity: 0,
                })
            } else {
                Some(MidiMessage::NoteOn {
                    channel,
                    note: d1,
                    velocity: d2,
                })
            }
        }
        0xB0 => Some(MidiMessage::ControlChange {
            channel,
            controller: d1,
            value: d2,
        }),
        0xE0 => Some(MidiMessage::PitchBend {
            channel,
            value_14bit: u16::from(d1) | (u16::from(d2) << 7),
        }),
        _ => None,
    }
}

/// Converts MIDI note number (e.g. 69 = A4) to frequency in Hz.
pub fn midi_note_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((f32::from(note) - 69.0) / 12.0)
}

/// Tracks 24-PPQN MIDI clock ticks into musical beats and seconds.
#[derive(Debug, Clone, Copy)]
pub struct BeatClock {
    pub bpm: f64,
    pub ticks: u64,
}

impl BeatClock {
    pub fn new(bpm: f64) -> Self {
        let bpm = if bpm.is_finite() {
            bpm.clamp(20.0, 400.0)
        } else {
            120.0
        };
        Self { bpm, ticks: 0 }
    }

    pub fn advance_tick(&mut self) {
        self.ticks = self.ticks.saturating_add(1);
    }

    pub fn beats(&self) -> f64 {
        (self.ticks as f64) / 24.0
    }

    pub fn seconds(&self) -> f64 {
        let bpm = if self.bpm.is_finite() {
            self.bpm.clamp(20.0, 400.0)
        } else {
            120.0
        };
        self.beats() * (60.0 / bpm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_parser_and_beat_clock_behave_accurately() {
        assert_eq!(
            parse_midi_bytes(&[0x92, 69, 100]),
            Some(MidiMessage::NoteOn {
                channel: 2,
                note: 69,
                velocity: 100
            })
        );
        assert_eq!(
            parse_midi_bytes(&[0x92, 69, 0]),
            Some(MidiMessage::NoteOff {
                channel: 2,
                note: 69,
                velocity: 0
            })
        );
        assert!((midi_note_to_hz(69) - 440.0).abs() < 1e-3);

        let mut clock = BeatClock::new(120.0);
        for _ in 0..24 {
            clock.advance_tick();
        }
        assert!((clock.beats() - 1.0).abs() < 1e-9);
        assert!((clock.seconds() - 0.5).abs() < 1e-9);

        let mut nan_clock = BeatClock::new(f64::NAN);
        assert_eq!(nan_clock.bpm, 120.0);
        for _ in 0..24 {
            nan_clock.advance_tick();
        }
        assert!((nan_clock.seconds() - 0.5).abs() < 1e-9);

        let zero = BeatClock {
            bpm: 0.0,
            ticks: 24,
        };
        assert!(zero.seconds().is_finite());
        let neg = BeatClock {
            bpm: -10.0,
            ticks: 24,
        };
        assert!(neg.seconds().is_finite());
    }
}

#[cfg(test)]
mod status_data_byte_tests {
    use super::*;

    #[test]
    fn rejects_status_valued_data_bytes() {
        assert_eq!(parse_midi_bytes(&[0x90, 0x80, 0x81]), None);
        assert!(parse_midi_bytes(&[0x90, 60, 100]).is_some());
    }
}
