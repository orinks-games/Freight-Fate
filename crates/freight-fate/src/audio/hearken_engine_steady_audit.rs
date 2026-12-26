#[test]
fn render_steady_engine_family_auditions_when_requested() {
    use super::diesel::AUDITION_BANKS;
    use std::io::{BufWriter, Write as _};

    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("steady_engine_families");
    std::fs::create_dir_all(&out_dir).expect("create steady engine audition directory");

    let segments = [
        (20.0, 650.0, 0.0, "650 RPM idle"),
        (2.0, 1200.0, 0.22, "Raise RPM and add light load"),
        (17.0, 1200.0, 0.22, "Light load, 1200 RPM"),
        (2.0, 1200.0, 0.80, "Increase load at 1200 RPM"),
        (17.0, 1200.0, 0.80, "Loaded, 1200 RPM"),
        (2.0, 1200.0, 0.0, "Release load at 1200 RPM"),
        (15.0, 1200.0, 0.0, "Unloaded, 1200 RPM"),
        (2.0, 650.0, 0.0, "Return to idle"),
        (17.0, 650.0, 0.0, "650 RPM idle"),
    ];
    let total_frames: usize = segments
        .iter()
        .map(|(seconds, ..)| frame_count(*seconds))
        .sum();
    let mut start = 0.0;
    let mut map = String::from(
        "Same closed-cab controls for all eight truck-specific engines. Engine mixer only.\n\n",
    );
    for (duration, _, _, label) in segments {
        let end = start + duration;
        std::fmt::Write::write_fmt(&mut map, format_args!("{start:.1}–{end:.1} s  {label}\n"))
            .unwrap();
        start = end;
    }
    std::fs::write(out_dir.join("listening_map.txt"), map).expect("write steady engine timing map");

    for (name, truck, bank) in AUDITION_BANKS {
        let mut audio = offline_mixer();
        audio.select_truck_engine(truck);
        audio.engine_start_with(false);
        assert_eq!(audio.hearken().unwrap().running_bank, Some(bank), "{truck}");
        let path = out_dir.join(format!("{name}_{truck}.wav"));
        let mut wav = BufWriter::new(std::fs::File::create(path).expect("create engine audition"));
        // The shared helper reserves storage for the samples it is told
        // about. Fill the two length fields for this streamed file instead.
        let mut header = ff_core::wav::pcm16_header(0, 2, SAMPLE_RATE);
        let bytes = u32::try_from(total_frames * 4).unwrap();
        header[4..8].copy_from_slice(&(36 + bytes).to_le_bytes());
        header[40..44].copy_from_slice(&bytes.to_le_bytes());
        wav.write_all(&header)
            .expect("write engine audition header");

        let (mut rpm_from, mut load_from) = (650.0, 0.0);
        let mut pcm = Vec::with_capacity(BLOCK * 4);
        for (seconds, rpm_to, load_to, label) in segments {
            let target = frame_count(seconds);
            let mut power = 0.0;
            for elapsed in (0..target).step_by(BLOCK) {
                let count = (target - elapsed).min(BLOCK);
                let x = elapsed as f64 / target as f64;
                let ease = x * x * (3.0 - 2.0 * x);
                audio.set_engine_rpm_with(
                    rpm_from + (rpm_to - rpm_from) * ease,
                    load_from + (load_to - load_from) * ease,
                );
                audio.update(count as f64 / f64::from(SAMPLE_RATE));
                let frames = render(&mut audio, count);
                assert_eq!(frames.len(), count);
                pcm.clear();
                for sample in frames.into_iter().flatten() {
                    assert!(sample.is_finite(), "{truck}: {label}");
                    power += f64::from(sample).powi(2);
                    pcm.extend_from_slice(
                        &((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes(),
                    );
                }
                wav.write_all(&pcm).expect("stream engine audition");
            }
            assert!(
                power / (2 * target) as f64 > MIN_RMS.powi(2),
                "{truck}: {label} was silent"
            );
            (rpm_from, load_from) = (rpm_to, load_to);
        }
        wav.flush().expect("finish engine audition");
    }
}
