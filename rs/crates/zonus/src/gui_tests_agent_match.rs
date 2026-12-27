use std::f64::consts::TAU;
use std::time::Instant;

use serde_json::json;
use zonus_agent_protocol::{AnalysisResponse, LoudnessStop};
use zonus_app_core::loudness_match::{LOUDNESS_TOLERANCE_LU, MAX_ROUNDS};
use zonus_model::project::ClipInput;
use zonus_wav::{SampleFormat, WavSpec, write_file};

use super::*;

struct Mix {
    fixture: Fixture,
    directory: TestDirectory,
    woken: mpsc::Receiver<()>,
    master: Uuid,
}

impl Mix {
    fn new(transient: bool) -> Self {
        let directory = TestDirectory::new();
        let mut fixture = Fixture::with_model(ShellModel::load(Some(&directory.0)));
        let woken = install_waker(&mut fixture);
        let project = &mut fixture.app.session.project;
        let master = project.master_track().unwrap();
        let track = project.add_track("Test signal", Uuid::nil());
        let rate = project.time_conv().rate();
        let samples: Vec<_> = (0..rate as usize * 2)
            .map(|frame| {
                if transient && frame % 8000 == 2000 {
                    0.8
                } else {
                    (0.1 * (TAU * 1000.0 * frame as f64 / rate).sin()) as f32
                }
            })
            .collect();
        write_file(
            directory.0.join("tone.wav"),
            WavSpec {
                sample_rate: rate as u32,
                channels: 2,
                format: SampleFormat::Float32,
            },
            None,
            &[&samples, &samples],
        )
        .unwrap();
        project.set_media_folders(&directory.0, &directory.0);
        project.add_clip(
            track,
            &ClipInput {
                name: "Test signal".into(),
                length: samples.len() as i64,
                source_rate: rate,
                media: "tone.wav".into(),
                ..ClipInput::default()
            },
            "tone.wav",
        );
        fixture
            .with(|app, host| app.set_agent_enabled(host, true))
            .unwrap();
        Self {
            fixture,
            directory,
            woken,
            master,
        }
    }

    fn send(&mut self, request: serde_json::Value) -> impl BufRead + use<> {
        let dir = self.directory.0.join(ENDPOINT_DIR);
        let request = serde_json::from_value(request).unwrap();
        let answer = send(&dir, &call(Some(&token(&dir)), request));
        pump(&mut self.fixture, &self.woken);
        answer
    }

    fn run(&mut self, request: serde_json::Value) -> AnalysisResponse {
        let reply = self.send(request);
        while self
            .fixture
            .with(|app, host| app.poll_agent_analysis(host, Instant::now()))
            .is_some()
        {}
        match receive(reply) {
            Reply::Ok {
                result: ReplyBody::Analysis(response),
            } => response,
            other => panic!("expected an analysis result, got {other:?}"),
        }
    }

    fn gain(&self) -> f32 {
        self.fixture.app.session.project.track_gain(self.master)
    }

    fn history(&self) -> (usize, usize) {
        self.fixture.app.session.project.graph().history_steps()
    }
}

#[test]
fn the_loop_matches_a_tone_and_commits_only_the_measured_setting() {
    let mut mix = Mix::new(false);
    let initial = mix.gain();
    let before = mix.history();
    let AnalysisResponse::MatchLoudness {
        changed,
        applied_round,
        rounds,
        stop,
        ..
    } = mix.run(json!({"tool":"match_loudness","target_lufs":-16.0,"max_true_peak":-1.0}))
    else {
        panic!("wrong reply");
    };
    assert!(changed);
    assert_eq!(stop, LoudnessStop::Matched);
    assert!((2..=MAX_ROUNDS).contains(&rounds.len()));
    let final_round = &rounds[applied_round];
    assert!((final_round.integrated_lufs.unwrap() + 16.0).abs() <= LOUDNESS_TOLERANCE_LU);
    assert!(final_round.true_peak_dbtp.unwrap() <= -1.0);
    assert_eq!(mix.gain(), final_round.master_gain);
    assert_eq!(mix.history(), (before.0 + 1, 0));
    let AnalysisResponse::Measure { report, .. } = mix.run(json!({"tool":"measure"})) else {
        panic!("wrong reply");
    };
    assert_eq!(report.integrated_lufs, final_round.integrated_lufs);
    let AnalysisResponse::MatchLoudness {
        changed,
        applied_round,
        rounds,
        stop,
        ..
    } = mix.run(json!({"tool":"match_loudness","target_lufs":-16.0,"max_true_peak":-1.0}))
    else {
        panic!("wrong reply");
    };
    assert_eq!(stop, LoudnessStop::Matched);
    assert!(!changed);
    assert_eq!(applied_round, 0);
    assert_eq!(rounds.len(), 1);
    assert_eq!(mix.history(), (before.0 + 1, 0));
    mix.fixture.command(commands::UNDO);
    assert_eq!(mix.gain(), initial);
}

#[test]
fn a_peak_limited_mix_keeps_the_best_safe_round_and_explains_the_stop() {
    let mut mix = Mix::new(true);
    let before = mix.history();
    let AnalysisResponse::MatchLoudness {
        applied_round,
        rounds,
        stop,
        limiter_id,
        ..
    } = mix.run(json!({"tool":"match_loudness","target_lufs":-14.0,"max_true_peak":-4.0}))
    else {
        panic!("wrong reply");
    };
    assert_eq!(limiter_id, None);
    assert_eq!(stop, LoudnessStop::PeakCeiling);
    assert!(rounds[0].true_peak_dbtp.unwrap() > -4.0);
    assert!(rounds[applied_round].true_peak_dbtp.unwrap() <= -4.0);
    assert_eq!(mix.history(), (before.0 + 1, 0));
}

#[test]
fn a_pending_match_discards_its_trials_if_the_project_changes() {
    let mut mix = Mix::new(false);
    let gain = mix.gain();
    let reply = mix.send(json!({"tool":"match_loudness","target_lufs":-16.0,"max_true_peak":-1.0}));
    mix.fixture.app.session.project.set_tempo(125.0);
    let history = mix.history();
    assert!(
        mix.fixture
            .with(|app, host| app.poll_agent_analysis(host, Instant::now()))
            .is_none()
    );
    assert_eq!(
        receive(reply),
        Reply::Error {
            error: Failure::ProjectChanged
        }
    );
    assert_eq!(gain, mix.gain());
    assert_eq!(history, mix.history());
}

#[test]
fn an_existing_master_limiter_can_reach_a_target_the_fader_cannot() {
    let Some((bundle, _)) = super::super::preset_bundles::isolated(
        "an_existing_master_limiter_can_reach_a_target_the_fader_cannot",
    ) else {
        return;
    };
    let mut mix = Mix::new(true);
    let library = zonus_plugin_host::clap::ClapLibrary::open(&bundle).unwrap();
    mix.fixture.app.audio.use_device_bundle(&bundle).unwrap();
    mix.fixture
        .app
        .fx
        .panel
        .set_registry(super::super::super::fx::device_registry(&[&library]));
    mix.fixture.app.refresh_plugin_menu();
    mix.fixture.with(|app, _| app.adopt_engine()).unwrap();
    let limiter = mix
        .fixture
        .app
        .session
        .project
        .add_effect(mix.master, "limiter");
    assert!(!limiter.is_nil());
    mix.fixture.with(|app, _| app.adopt_engine()).unwrap();
    let before = mix.history();
    let AnalysisResponse::MatchLoudness {
        limiter_id,
        changed,
        applied_round,
        rounds,
        stop,
        ..
    } = mix.run(json!({"tool":"match_loudness","target_lufs":-14.0,"max_true_peak":-4.0}))
    else {
        panic!("wrong reply");
    };
    assert_eq!(limiter_id, Some(limiter));
    assert!(changed);
    assert_eq!(stop, LoudnessStop::Matched, "{rounds:#?}");
    let kept = &rounds[applied_round];
    assert!(kept.limiter_input_db.unwrap() > rounds[0].limiter_input_db.unwrap());
    assert!(kept.true_peak_dbtp.unwrap() <= -4.0);
    assert!((kept.integrated_lufs.unwrap() + 14.0).abs() <= LOUDNESS_TOLERANCE_LU);
    assert_eq!(mix.history(), (before.0 + 1, 0));
    let AnalysisResponse::Measure { report, .. } = mix.run(json!({"tool":"measure"})) else {
        panic!("wrong reply");
    };
    assert_eq!(report.integrated_lufs, kept.integrated_lufs);
    assert_eq!(report.true_peak_dbtp, kept.true_peak_dbtp);
    mix.fixture.command(commands::UNDO);
    assert_eq!(mix.gain(), rounds[0].master_gain);
    let AnalysisResponse::Measure { report, .. } = mix.run(json!({"tool":"measure"})) else {
        panic!("wrong reply");
    };
    assert_eq!(report.integrated_lufs, rounds[0].integrated_lufs);
    assert_eq!(report.true_peak_dbtp, rounds[0].true_peak_dbtp);
}
