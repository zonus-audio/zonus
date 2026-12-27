//! A bounded loudness search. Trials affect fresh offline engines. Only one measured state can
//! be committed to the project, in one history step.

use zonus_agent_protocol::{AgentError, AnalysisReport, LoudnessRound, LoudnessStop};
use zonus_box::Uuid;
use zonus_engine::offline_build::OfflineEngine;
use zonus_engine::runtime_devices::RuntimeDevice;
use zonus_model::fader_law::fader_top_gain;
use zonus_model::project::{PathPoint, Project};
use zonus_model::schema::{key, param_key};

pub const LOUDNESS_TOLERANCE_LU: f64 = 0.2;
pub const MAX_ROUNDS: usize = 6;
const PEAK_MARGIN_DB: f64 = 0.05;
const INPUT: &str = "input";
const CEILING: &str = "ceiling";

#[derive(Clone, Copy, PartialEq)]
struct LimiterSettings {
    input: f32,
    ceiling: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Settings {
    gain: f32,
    limiter: Option<LimiterSettings>,
}

struct Limiter {
    id: Uuid,
    before_fader: bool,
    input_range: (f64, f64),
    ceiling_range: (f64, f64),
    initial: LimiterSettings,
}

/// None means the proposed settings should be rendered. A stop reason means the report is ready.
pub struct LoudnessMatch {
    master: Uuid,
    target: f64,
    peak: f64,
    limiter: Option<Limiter>,
    initial: Settings,
    current: Settings,
    measured: Vec<Settings>,
    rounds: Vec<LoudnessRound>,
    best: Option<(usize, f64)>,
}

impl LoudnessMatch {
    pub fn new(
        project: &Project,
        offline: &OfflineEngine,
        target: f64,
        peak: f64,
    ) -> Result<Self, AgentError> {
        if !target.is_finite() || !peak.is_finite() {
            return Err(crate::agent::invalid(
                "Loudness and true-peak targets must be finite.",
            ));
        }
        let master = project
            .master_track()
            .ok_or_else(|| crate::agent::invalid("The project has no master track."))?;
        let gain = project.track_gain(master);
        if !gain.is_finite() || gain < 0.0 {
            return Err(crate::agent::invalid("The master gain is invalid."));
        }
        if project.is_automation_reading_now(master, key::GAIN) {
            return Err(crate::agent::invalid(
                "An automation lane in Read mode drives the master fader.",
            ));
        }
        let limiter = master_limiter(project, offline, master);
        let initial = Settings {
            gain,
            limiter: limiter.as_ref().map(|l| l.initial),
        };
        Ok(Self {
            master,
            target,
            peak,
            limiter,
            initial,
            current: initial,
            measured: Vec::new(),
            rounds: Vec::new(),
            best: None,
        })
    }

    pub fn limiter_id(&self) -> Option<Uuid> {
        self.limiter.as_ref().map(|l| l.id)
    }

    /// Apply only the difference from the snapshot to a fresh offline build.
    pub fn apply_trial(&self, offline: &mut OfflineEngine) -> Result<(), String> {
        let master = offline
            .engine
            .master_index()
            .ok_or("The offline render has no master.")?;
        let track = &offline.engine.tracks()[master];
        if track.box_id() != self.master {
            return Err("The offline master has changed.".into());
        }
        track.params().set_gain(self.current.gain);
        if let (Some(limiter), Some(settings)) = (&self.limiter, self.current.limiter) {
            for (key, initial, value) in [
                (INPUT, limiter.initial.input, settings.input),
                (CEILING, limiter.initial.ceiling, settings.ceiling),
            ] {
                if initial != value && !offline.queue_parameter(limiter.id, key, value) {
                    return Err(format!(
                        "Could not set the offline limiter's {key} parameter."
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn observe(&mut self, report: &AnalysisReport) -> Option<LoudnessStop> {
        let index = self.rounds.len();
        self.rounds.push(LoudnessRound {
            master_gain: self.current.gain,
            limiter_input_db: self.current.limiter.map(|l| l.input),
            limiter_ceiling_db: self.current.limiter.map(|l| l.ceiling),
            integrated_lufs: report.integrated_lufs,
            true_peak_dbtp: report.true_peak_dbtp,
        });
        self.measured.push(self.current);
        let (Some(level), Some(peak)) = (report.integrated_lufs, report.true_peak_dbtp) else {
            return Some(LoudnessStop::NoMeasurableLoudness);
        };
        let delta = self.target - level;
        if peak <= self.peak && self.best.is_none_or(|(_, error)| delta.abs() < error) {
            self.best = Some((index, delta.abs()));
        }
        if delta.abs() <= LOUDNESS_TOLERANCE_LU && peak <= self.peak {
            return Some(LoudnessStop::Matched);
        }
        if self.rounds.len() >= MAX_ROUNDS {
            return Some(LoudnessStop::RoundLimit);
        }
        if self.current.gain == 0.0 {
            return Some(LoudnessStop::NoMeasurableLoudness);
        }

        let headroom = self.peak - peak;
        let gain_db = gain_to_db(self.current.gain);
        let gain_change = if delta < headroom {
            delta
        } else {
            headroom - PEAK_MARGIN_DB
        };
        let mut next = self.current;
        next.gain = 10.0_f64
            .powf((gain_db + gain_change) / 20.0)
            .min(f64::from(fader_top_gain())) as f32;
        let next_db = gain_to_db(next.gain);
        let residual = delta - (next_db - gain_db);

        if let (Some(limiter), Some(settings)) = (&self.limiter, &mut next.limiter)
            && (delta > LOUDNESS_TOLERANCE_LU && residual > LOUDNESS_TOLERANCE_LU
                || self.current.limiter != self.initial.limiter && headroom < 0.0)
            && next.gain > 0.0
        {
            let (min_input, max_input) = limiter.input_range;
            let (min_ceiling, max_ceiling) = limiter.ceiling_range;
            let output_gain = if limiter.before_fader { next_db } else { 0.0 };
            let mut ceiling =
                (self.peak - output_gain - PEAK_MARGIN_DB).min(f64::from(settings.ceiling));
            if self.current.limiter != self.initial.limiter && headroom < 0.0 {
                ceiling = ceiling.min(f64::from(settings.ceiling) + headroom - PEAK_MARGIN_DB);
            }
            settings.ceiling = ceiling.clamp(min_ceiling, max_ceiling) as f32;
            settings.input =
                (f64::from(settings.input) + residual.max(0.0)).clamp(min_input, max_input) as f32;
        }

        let equivalent = |previous: &Settings| {
            previous.limiter == next.limiter
                && (previous.gain == next.gain
                    || (gain_to_db(previous.gain) - next_db).abs() < 0.001)
        };
        if self.measured.iter().any(equivalent) {
            return Some(
                if self.current.limiter == self.initial.limiter && delta > headroom {
                    LoudnessStop::PeakCeiling
                } else if next.gain == fader_top_gain() {
                    LoudnessStop::FaderLimit
                } else if self.current.limiter != self.initial.limiter && equivalent(&self.current)
                {
                    LoudnessStop::LimiterLimit
                } else {
                    LoudnessStop::NoProgress
                },
            );
        }
        self.current = next;
        None
    }

    pub fn into_rounds(self) -> Vec<LoudnessRound> {
        self.rounds
    }

    pub fn applied_round(&self) -> usize {
        self.best.map_or(0, |(index, _)| index)
    }

    pub fn changes_limiter(&self) -> bool {
        self.measured
            .get(self.applied_round())
            .is_some_and(|settings| settings.limiter != self.initial.limiter)
    }

    pub fn commit(&self, project: &mut Project) -> Result<bool, AgentError> {
        let Some(&settings) = self.measured.get(self.applied_round()) else {
            return Ok(false);
        };
        if settings == self.initial {
            return Ok(false);
        }
        if project.graph().is_in_transaction() {
            return Err(AgentError::EditInProgress);
        }
        if project.master_track() != Some(self.master)
            || project.track_gain(self.master) != self.initial.gain
        {
            return Err(crate::agent::invalid(
                "The master gain changed during measurement.",
            ));
        }
        if project.is_automation_reading_now(self.master, key::GAIN) {
            return Err(crate::agent::invalid(
                "An automation lane in Read mode drives the master fader.",
            ));
        }
        if settings.limiter != self.initial.limiter
            && let Some(limiter) = &self.limiter
        {
            crate::agent::editable_device(project, limiter.id)?;
            if [INPUT, CEILING]
                .iter()
                .any(|key| project.is_automation_reading_now(limiter.id, &param_key(key)))
            {
                return Err(crate::agent::invalid(
                    "An automation lane in Read mode drives the master limiter.",
                ));
            }
        }
        let revision = project.graph().sync_count();
        project.graph_mut().begin_transaction();
        if settings.gain != self.initial.gain {
            project.set_track_gain(self.master, settings.gain);
        }
        if let (Some(limiter), Some(next)) = (&self.limiter, settings.limiter) {
            if next.input != limiter.initial.input {
                project.set_effect_param(limiter.id, INPUT, next.input);
            }
            if next.ceiling != limiter.initial.ceiling {
                project.set_effect_param(limiter.id, CEILING, next.ceiling);
            }
        }
        project.graph_mut().commit_transaction();
        Ok(project.graph().sync_count() != revision)
    }
}

fn gain_to_db(gain: f32) -> f64 {
    20.0 * f64::from(gain).log10()
}

fn master_limiter(project: &Project, offline: &OfflineEngine, master: Uuid) -> Option<Limiter> {
    let master_box = project.track_box(master)?;
    let mut candidates = project
        .fx_tree_ids(master)
        .into_iter()
        .enumerate()
        .filter(|&(index, tree)| {
            (index != 0 || !master_box.get(key::FX_CHAIN_BYPASS).to_bool())
                && project.is_fx_tree_enabled(tree)
                && project.fx_tree_wet(tree) == 1.0
        })
        .flat_map(|(_, tree)| {
            let order = project.fx_order(tree);
            let soloed: Vec<_> = order
                .iter()
                .copied()
                .filter(|&id| {
                    project
                        .graph()
                        .get_box(id)
                        .is_some_and(|b| b.get(key::SOLOED).to_bool())
                })
                .collect();
            order.into_iter().filter_map(move |id| {
                let b = project.graph().get_box(id)?;
                if b.get(key::DEVICE_ID).to_text() != "limiter"
                    || zonus_model::plugin::is_hosted(b)
                    || b.get(key::BYPASS).to_bool()
                    || b.get(key::MUTED).to_bool()
                    || (!soloed.is_empty() && !soloed.contains(&id))
                    || (b.has(key::MIX) && b.get(key::MIX).to_double() != 1.0)
                    || [INPUT, CEILING]
                        .iter()
                        .any(|key| project.is_automation_reading_now(id, &param_key(key)))
                {
                    return None;
                }
                let device = offline.devices().get(id)?;
                let (input, input_range) = param(device, INPUT)?;
                let (ceiling, ceiling_range) = param(device, CEILING)?;
                Some(Limiter {
                    id,
                    before_fader: project.fx_tree_tap(tree) != PathPoint::PostFader,
                    input_range,
                    ceiling_range,
                    initial: LimiterSettings { input, ceiling },
                })
            })
        });
    let limiter = candidates.next()?;
    candidates.next().is_none().then_some(limiter)
}

fn param(device: &RuntimeDevice, key: &str) -> Option<(f32, (f64, f64))> {
    let param = device
        .params()
        .iter()
        .find(|p| p.key == key && !p.flags.read_only)?;
    let value = device.param_value(param.id)?;
    (value.is_finite()
        && param.min.is_finite()
        && param.max.is_finite()
        && (param.min..=param.max).contains(&value))
    .then_some((value as f32, (param.min, param.max)))
}
