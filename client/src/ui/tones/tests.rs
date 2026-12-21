use super::*;

const VOICES: [Voice; 4] = [Voice::Bell, Voice::Metal, Voice::Wood, Voice::Paper];

fn part(voice: Voice, start: f32, seconds: f32) -> Part {
    let (pitch, volume) = (440.0, 0.5);
    Part {
        voice,
        start,
        pitch,
        seconds,
        volume,
    }
}

fn loudest(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |most, sample| most.max(sample.abs()))
}

#[test]
fn a_part_is_never_louder_than_its_volume() {
    for voice in VOICES {
        let tone = Tone::mix(&[part(voice, 0.0, 0.3)]);
        let loudest = tone.loudest();
        assert!((0.05..=0.5).contains(&loudest), "{voice:?}: {loudest}");
    }
}

#[test]
fn nothing_starts_or_ends_with_a_click() {
    for voice in VOICES {
        let tone = Tone::mix(&[part(voice, 0.0, 0.3)]);
        for edge in [tone.samples.first(), tone.samples.last()] {
            assert!(edge.unwrap().abs() < 0.001, "{voice:?}: {edge:?}");
        }
    }
}

#[test]
fn parts_are_mixed_at_their_time() {
    let late = part(Voice::Bell, 0.2, 0.1);
    let tone = Tone::mix(&[late]);
    assert!((tone.seconds() - 0.3).abs() < 0.001);
    let start = (0.2 * RATE.get() as f32) as usize;
    assert_eq!(loudest(&tone.samples[..start]), 0.0);
    assert!(loudest(&tone.samples[start..]) > 0.0);

    let both = Tone::mix(&[part(Voice::Wood, 0.0, 0.3), late]);
    let first = Tone::mix(&[part(Voice::Wood, 0.0, 0.3)]);
    let pairs = first.samples.iter().zip(&*tone.samples);
    let sum: Vec<_> = pairs.map(|(a, b)| a + b).collect();
    assert_eq!(*both.samples, sum);
}

#[test]
fn the_audio_system_reads_the_whole_tone() {
    let tone = Tone::mix(&[part(Voice::Bell, 0.0, 0.1)]);
    let reader = tone.decoder();
    assert_eq!(reader.channels().get(), 1);
    let length = reader.total_duration().unwrap().as_secs_f32();
    assert!((length - tone.seconds()).abs() < 0.001);
    assert_eq!(reader.collect::<Vec<_>>(), *tone.samples);
}
