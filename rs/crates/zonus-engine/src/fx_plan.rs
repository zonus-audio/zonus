//! The FX tree compiled into a schedule.
//!
//! Each device that is heard becomes a step, in an order where everything it reads has already
//! run. A step's input is the SUM of its sources; its MIDI comes from one source (the chain's input
//! until a device that produces MIDI replaces it, and a parallel branch starts from a copy). Latency
//! is compensated: a node's delay is the latest of its inputs (its MIDI source and
//! its sidechain feed included) plus its own latency, bypassed or not, and every input arriving
//! earlier than that is put through a delay line for the difference.

use zonus_model::fx_tree::{self, Kind, Node};

use crate::fx_graph::FxGraph;

/// Where a signal comes from: the chain's input, or a device's output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Src {
    Input,
    Slot(usize),
}

/// A pure delay by `d` samples.
#[derive(Clone, Debug)]
pub(crate) struct DelayLine {
    buf: Vec<f32>,
    read: usize,
    write: usize,
}

impl DelayLine {
    fn new(d: usize) -> Self {
        Self {
            buf: vec![0.0; d + 1],
            read: 0,
            write: d,
        }
    }

    pub(crate) fn push(&mut self, x: f32) -> f32 {
        self.buf[self.write] = x;
        let y = self.buf[self.read];
        self.read = (self.read + 1) % self.buf.len();
        self.write = (self.write + 1) % self.buf.len();
        y
    }

    pub(crate) fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// One source into a step (or into the chain's output), delayed by a line per channel.
#[derive(Debug)]
pub(crate) struct Conn {
    pub(crate) src: Src,
    /// Empty when the source needs no delay.
    pub(crate) lines: Vec<DelayLine>,
}

impl Conn {
    pub(crate) fn new(src: Src, delay: usize, channels: usize) -> Self {
        Self {
            src,
            lines: if delay > 0 {
                (0..channels).map(|_| DelayLine::new(delay)).collect()
            } else {
                Vec::new()
            },
        }
    }
}

#[derive(Debug)]
pub(crate) struct Step {
    pub(crate) slot: usize,
    pub(crate) sources: Vec<Conn>,
    /// The sidechain feed, delayed to the node's input delay.
    pub(crate) sc_lines: Vec<DelayLine>,
    /// Where its MIDI comes from, when it accepts MIDI.
    pub(crate) midi: Option<Src>,
}

#[derive(Debug)]
pub(crate) struct Plan {
    pub(crate) steps: Vec<Step>,
    /// What reaches the chain's output; none is silence.
    pub(crate) outs: Vec<Conn>,
    /// The chain's MIDI output: the input when nothing in it makes MIDI.
    pub(crate) midi_out: Src,
    /// The chain's delay: its longest path.
    pub(crate) latency: usize,
}

struct Builder<'a> {
    g: &'a FxGraph,
    /// Node delay per slot (the input's is 0).
    delay: Vec<usize>,
    steps: Vec<Step>,
}

impl Builder<'_> {
    fn delay_of(&self, s: Src) -> usize {
        match s {
            Src::Input => 0,
            Src::Slot(i) => self.delay[i],
        }
    }

    fn subtree_has_solo(&self, n: &Node) -> bool {
        if n.is_device() {
            return usize::try_from(n.device)
                .ok()
                .and_then(|d| self.g.slots.get(d))
                .is_some_and(|s| s.soloed);
        }
        n.children.iter().any(|c| self.subtree_has_solo(c))
    }

    /// Wire `n` reading `inputs`, returning its outputs; `midi` is the node MIDI is read from,
    /// moved on by a device that produces it.
    fn wire(&mut self, n: &Node, inputs: &[Src], midi: &mut Src) -> Vec<Src> {
        match n.kind {
            Kind::Device => {
                let Some(i) = usize::try_from(n.device)
                    .ok()
                    .filter(|i| *i < self.g.slots.len())
                else {
                    return inputs.to_vec(); // an unknown leaf passes through
                };
                let slot = &self.g.slots[i];
                if slot.muted {
                    return Vec::new(); // silence downstream, or nothing added to a sum
                }
                let accepts = slot.info.accepts_midi();
                let sc = slot.info.sidechain_inputs() * self.g.channels_per_sidechain;
                let mut max = inputs.iter().map(|s| self.delay_of(*s)).max().unwrap_or(0);
                if accepts {
                    max = max.max(self.delay_of(*midi));
                }
                let channels = self.g.channels;
                let sources = inputs
                    .iter()
                    .map(|s| Conn::new(*s, max - self.delay_of(*s), channels))
                    .collect();
                let sc_lines = if max > 0 {
                    (0..sc).map(|_| DelayLine::new(max)).collect()
                } else {
                    Vec::new()
                };
                self.steps.push(Step {
                    slot: i,
                    sources,
                    sc_lines,
                    midi: accepts.then_some(*midi),
                });
                self.delay[i] = max + slot.info.latency as usize;
                if slot.info.produces_midi() {
                    *midi = Src::Slot(i);
                }
                vec![Src::Slot(i)]
            }
            Kind::Serial => {
                let mut cur = inputs.to_vec();
                for c in &n.children {
                    cur = self.wire(c, &cur, midi);
                }
                cur
            }
            Kind::Parallel => {
                // A soloed device in one branch silences the branches without one.
                let local_solo = self.subtree_has_solo(n);
                let mut outs = Vec::new();
                for c in &n.children {
                    if local_solo && !self.subtree_has_solo(c) {
                        continue;
                    }
                    // Each branch starts from the MIDI the split arrived with; what leaves the split
                    // is that same source.
                    let mut branch_midi = *midi;
                    outs.extend(self.wire(c, inputs, &mut branch_midi));
                }
                outs
            }
        }
    }
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            outs: vec![Conn::new(Src::Input, 0, 0)],
            midi_out: Src::Input,
            latency: 0,
        }
    }
}

impl Plan {
    pub(crate) fn compile(g: &FxGraph) -> Plan {
        // What is HEARD: the layout less every device standing in for one this machine cannot make.
        let mut heard = g.root.clone();
        let n = g.slots.len();
        fx_tree::drop_devices(&mut heard, &|d| {
            usize::try_from(d)
                .ok()
                .and_then(|d| g.slots.get(d))
                .is_none_or(|s| s.info.missing)
        });
        let mut b = Builder {
            g,
            delay: vec![0; n],
            steps: Vec::new(),
        };
        let mut midi = Src::Input;
        // The whole chain's bypass is not wired: it is read each block (`FxGraph::process`), so a
        // switch is heard at once and the chain keeps its latency.
        let outs = b.wire(&heard, &[Src::Input], &mut midi);
        let max = outs.iter().map(|s| b.delay_of(*s)).max().unwrap_or(0);
        let latency = max.max(b.delay_of(midi));
        let outs = outs
            .iter()
            .map(|s| Conn::new(*s, max - b.delay_of(*s), g.channels))
            .collect();
        Plan {
            steps: b.steps,
            outs,
            midi_out: midi,
            latency,
        }
    }

    pub(crate) fn clear_delays(&mut self) {
        let conns = self.steps.iter_mut().flat_map(|s| s.sources.iter_mut());
        for c in conns.chain(self.outs.iter_mut()) {
            c.lines.iter_mut().for_each(DelayLine::clear);
        }
        for s in &mut self.steps {
            s.sc_lines.iter_mut().for_each(DelayLine::clear);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delay_line_delays_by_its_length() {
        let mut d = DelayLine::new(3);
        let out: Vec<f32> = [1.0, 2.0, 3.0, 4.0, 5.0]
            .iter()
            .map(|x| d.push(*x))
            .collect();
        assert_eq!(out, [0.0, 0.0, 0.0, 1.0, 2.0]);
    }
}
