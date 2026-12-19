//! Microphone capture: meter math, config validation, chunking and the fake-source path.
use rusty_gui::platform::mic::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn cfg(rate: u32, ms: u32) -> MicConfig {
    MicConfig {
        sample_rate: rate,
        chunk_ms: ms,
    }
}

#[test]
fn config_ranges_and_chunk_size() {
    assert!(cfg(16_000, 40).validate().is_ok());
    assert_eq!(cfg(16_000, 40).chunk_frames(), 640);
    assert_eq!(cfg(44_100, 10).chunk_frames(), 441);
    for bad in [
        cfg(7_999, 40),
        cfg(96_001, 40),
        cfg(16_000, 9),
        cfg(16_000, 1_001),
    ] {
        assert!(matches!(bad.validate(), Err(MicError::InvalidConfig(_))));
    }
    let sink: MicSink = Arc::new(|_| {});
    assert!(matches!(
        Microphone::open(cfg(1, 40), sink),
        Err(MicError::InvalidConfig(_))
    ));
}

#[test]
fn meter_matches_the_original_curve_and_eases_down() {
    assert_eq!(Meter::rms(&[]), 0.0);
    assert_eq!(Meter::rms(&[0; 8]), 0.0);
    let full = Meter::rms(&[i16::MIN; 4]);
    assert!((full - 1.0).abs() < 1e-6);
    let half = Meter::rms(&[16384, -16384, 16384, -16384]);
    assert!((half - 0.5).abs() < 1e-6);
    assert_eq!(Meter::shape(-1.0), 0.0);
    assert_eq!(Meter::shape(0.5), 1.0);
    let quiet = Meter::shape(0.05);
    assert!((quiet - (0.05f32 * 3.2).powf(0.7)).abs() < 1e-6);
    let mut meter = Meter::new();
    let loud = meter.push(&[16384; 32]);
    assert!(loud > 0.9);
    let after = meter.push(&[0; 32]);
    assert!(
        (after - loud * 0.75).abs() < 1e-5,
        "falls by a quarter of the gap"
    );
    assert!(meter.push(&[0; 32]) < after);
    assert_eq!(meter.level(), meter.level());
}

#[derive(Default)]
struct Shared {
    sink: Mutex<Option<Arc<dyn PcmSink>>>,
    stops: Mutex<u32>,
}
struct Fake {
    shared: Arc<Shared>,
    fail: Option<MicError>,
}
impl MicSource for Fake {
    fn start(&mut self, sink: Arc<dyn PcmSink>) -> Result<(), MicError> {
        if let Some(e) = self.fail.clone() {
            return Err(e);
        }
        *self.shared.sink.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink);
        Ok(())
    }
    fn stop(&mut self) {
        *self.shared.stops.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    }
}

fn collect() -> (MicSink, Arc<Mutex<Vec<MicEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    (
        Arc::new(move |e| seen.lock().unwrap_or_else(|e| e.into_inner()).push(e)),
        events,
    )
}

#[test]
fn odd_blocks_are_regrouped_into_exact_metered_chunks() {
    let shared = Arc::new(Shared::default());
    let (sink, events) = collect();
    let mic = Microphone::with_source(
        cfg(8_000, 10),
        Box::new(Fake {
            shared: shared.clone(),
            fail: None,
        }),
        sink,
    )
    .unwrap();
    let pcm = shared.sink.lock().unwrap().clone().unwrap();
    // 80 frames per chunk: 50 + 150 + 10 delivers two chunks and keeps 30.
    pcm.pcm(&[1000; 50]);
    assert!(events.lock().unwrap().is_empty());
    pcm.pcm(&[1000; 150]);
    pcm.pcm(&[0; 10]);
    {
        let got = events.lock().unwrap();
        assert_eq!(got.len(), 2);
        for event in got.iter() {
            let MicEvent::Chunk(chunk) = event else {
                panic!("unexpected {event:?}")
            };
            assert_eq!(chunk.samples.len(), 80);
            assert!(chunk.level > 0.0 && chunk.level <= 1.0);
        }
    }
    pcm.pcm(&[0; 50]);
    let got = events.lock().unwrap();
    assert_eq!(got.len(), 3);
    let (MicEvent::Chunk(a), MicEvent::Chunk(c)) = (&got[0], &got[2]) else {
        panic!()
    };
    assert!(c.level < a.level, "silence eases the meter down");
    drop(got);
    drop(mic);
    assert_eq!(*shared.stops.lock().unwrap(), 1);
}

#[test]
fn stop_is_idempotent_and_failures_reach_the_sink() {
    let shared = Arc::new(Shared::default());
    let (sink, events) = collect();
    let mut mic = Microphone::with_source(
        cfg(16_000, 40),
        Box::new(Fake {
            shared: shared.clone(),
            fail: None,
        }),
        sink,
    )
    .unwrap();
    let pcm = shared.sink.lock().unwrap().clone().unwrap();
    pcm.failed(MicError::NotFound);
    assert_eq!(
        events.lock().unwrap().as_slice(),
        &[MicEvent::Failed(MicError::NotFound)]
    );
    mic.stop();
    mic.stop();
    drop(mic);
    assert_eq!(*shared.stops.lock().unwrap(), 1);

    let (sink, _) = collect();
    let refused = Microphone::with_source(
        cfg(16_000, 40),
        Box::new(Fake {
            shared,
            fail: Some(MicError::Denied),
        }),
        sink,
    );
    assert!(matches!(refused, Err(MicError::Denied)));
    assert!(MicError::Busy.to_string().contains("in use"));
}

#[test]
fn permission_queries_do_not_panic() {
    let _ = microphone_permission();
    let _ = request_microphone_permission(Duration::from_millis(1));
}
