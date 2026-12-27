//! What every track of a block receives from the others, and in which order (the parallel engine's
//! pull model): a track no longer pushes into its parent, its
//! send targets and its sidechain readers; each target pulls its inputs from its sources' published
//! buffers when it starts. The list is built by walking the serial engine's order and each source's
//! deliveries in the order the serial engine made them, so a target's buffer receives exactly the
//! sequence of additions it always did -- the sum is bit for bit the serial one, whatever thread runs
//! what.
//!
//! A delivery the serial engine made to a target it had already rendered (a feedback cycle's) went
//! into a buffer nobody read again; it is left out, which is also what keeps the graph of sources
//! acyclic.

use zonus_box::Uuid;

use crate::track::{SendTap, Track};

/// How a target receives one source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Feed {
    /// Into its parent, or into the master mix: the source's post-fader output, when it feeds the
    /// mix at all (`master_send`, read when pulled).
    Parent,
    /// Send `k` of the source, tapped where the send says; gain, pan and mute read when pulled.
    Send(usize),
    /// A sidechain feed slot of the target, from one tap of the source.
    Sidechain { slot: usize, tap: SendTap },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Contribution {
    pub src: usize,
    pub feed: Feed,
}

/// Every target's contributions, in the serial engine's order. Targets are the tracks by index and
/// one more, `mix_target()`: the master mix the top-level tracks feed.
#[derive(Debug, Default)]
pub(crate) struct BlockPlan {
    /// Per track, its place in the block's order.
    pos: Vec<usize>,
    /// Target `t`'s contributions are `entries[start[t]..start[t + 1]]`.
    start: Vec<usize>,
    entries: Vec<Contribution>,
    /// The deliveries in walk order, before they are grouped by target.
    raw: Vec<(usize, Contribution)>,
    /// Per target, where its next entry goes while grouping; reused per task as the time its
    /// chain of sources finished by (`work_and_critical_path`).
    cursor: Vec<usize>,
    /// The tracks that are tasks, in the serial order: all but the master (the mix's destination,
    /// rendered after them) and the VCAs (no audio).
    tasks: Vec<usize>,
}

impl BlockPlan {
    /// Room for `tracks` as a stage holds them, so a block's build allocates nothing.
    pub(crate) fn with_capacity_for(tracks: &[Track]) -> Self {
        let n = tracks.len();
        let feeds: usize = tracks
            .iter()
            .map(|t| t.sends().len() + 1 + t.num_sidechain_slots())
            .sum();
        Self {
            pos: vec![0; n],
            start: vec![0; n + 2],
            entries: Vec::with_capacity(feeds),
            raw: Vec::with_capacity(feeds),
            cursor: vec![0; n + 1],
            tasks: Vec::with_capacity(n),
        }
    }

    /// The target index of the master mix.
    pub(crate) fn mix_target(&self) -> usize {
        self.pos.len()
    }

    /// The tracks rendered as tasks, in the serial order.
    pub(crate) fn tasks(&self) -> &[usize] {
        &self.tasks
    }

    /// Target `t`'s contributions, in the order they are added.
    pub(crate) fn inputs_of(&self, t: usize) -> &[Contribution] {
        self.start
            .get(t..t + 2)
            .map_or(&[], |s| &self.entries[s[0]..s[1]])
    }

    /// The plan for this block: `order` is the serial engine's (Kahn, a cycle's tracks appended),
    /// `parent_index` and `sc_readers` this block's.
    pub(crate) fn build(
        &mut self,
        tracks: &[Track],
        order: &[usize],
        parent_index: &[Option<usize>],
        sc_readers: &[Vec<(usize, usize)>],
    ) {
        let n = tracks.len();
        // Sized here too: a test may change the tracks after the stage was built (not the audio
        // thread, whose stage is sized for its tracks).
        self.pos.resize(n, usize::MAX);
        self.start.resize(n + 2, 0);
        for (k, &i) in order.iter().enumerate() {
            self.pos[i] = k;
        }
        self.raw.clear();
        self.tasks.clear();
        for &i in order {
            let t = &tracks[i];
            if t.is_master() || t.is_vca() {
                continue; // the serial engine renders neither in its loop: they deliver nothing
            }
            self.tasks.push(i);
            for &(ti, slot) in &sc_readers[i] {
                let tap = tracks[ti].sidechain_tap(slot);
                if tap != SendTap::PostFader {
                    self.deliver(tracks, i, ti, Feed::Sidechain { slot, tap });
                }
            }
            self.sends(tracks, i, false);
            for &(ti, slot) in &sc_readers[i] {
                let tap = tracks[ti].sidechain_tap(slot);
                if tap == SendTap::PostFader {
                    self.deliver(tracks, i, ti, Feed::Sidechain { slot, tap });
                }
            }
            match parent_index[i] {
                Some(p) if p != i => self.deliver(tracks, i, p, Feed::Parent),
                Some(_) => {}
                None => {
                    let mix = self.mix_target();
                    self.raw.push((
                        mix,
                        Contribution {
                            src: i,
                            feed: Feed::Parent,
                        },
                    ));
                }
            }
            self.sends(tracks, i, true);
        }
        self.group(n + 1);
    }

    /// Source `i`'s sends on one side of its fader, by index.
    fn sends(&mut self, tracks: &[Track], i: usize, post: bool) {
        for (k, s) in tracks[i].sends().iter().enumerate() {
            if (s.tap == SendTap::PostFader) != post {
                continue;
            }
            if let Some(ti) = index_of_box(tracks, s.target).filter(|ti| *ti != i) {
                self.deliver(tracks, i, ti, Feed::Send(k));
            }
        }
    }

    /// One delivery, kept when the serial engine's target still read it: a track rendered after
    /// the source, or the master, whose sidechain is read after every track. A VCA carries no
    /// audio, and the master's own buffer is not its input (the mix is).
    fn deliver(&mut self, tracks: &[Track], src: usize, target: usize, feed: Feed) {
        let t = &tracks[target];
        let read = if t.is_vca() {
            false
        } else if t.is_master() {
            matches!(feed, Feed::Sidechain { .. })
        } else {
            self.pos[target] > self.pos[src]
        };
        if read {
            self.raw.push((target, Contribution { src, feed }));
        }
    }

    /// This block's work, the sum of its tasks' times, and its critical path: the longest chain of
    /// tasks each waiting for the one before (in ns, from each track's `TrackPerf::last_ns`). More
    /// threads cannot bring a block below its critical path.
    pub(crate) fn work_and_critical_path(&mut self, tracks: &[Track]) -> (u64, u64) {
        use std::sync::atomic::Ordering;
        let (mut work, mut critical) = (0u64, 0u64);
        self.cursor.resize(tracks.len() + 1, 0);
        for k in 0..self.tasks.len() {
            let t = self.tasks[k];
            let own = tracks[t].perf().last_ns.load(Ordering::Relaxed);
            let after = self
                .inputs_of(t)
                .iter()
                .map(|c| self.cursor[c.src] as u64)
                .max()
                .unwrap_or(0);
            let done = after + own;
            self.cursor[t] = done as usize;
            work += own;
            critical = critical.max(done);
        }
        (work, critical)
    }

    /// `raw` grouped by target, each group in walk order (a counting sort, which is stable).
    fn group(&mut self, targets: usize) {
        self.start[..=targets].fill(0);
        for (t, _) in &self.raw {
            self.start[t + 1] += 1;
        }
        for t in 0..targets {
            self.start[t + 1] += self.start[t];
        }
        self.entries.clear();
        self.entries.resize(
            self.raw.len(),
            Contribution {
                src: 0,
                feed: Feed::Parent,
            },
        );
        self.cursor.resize(targets, 0);
        self.cursor.copy_from_slice(&self.start[..targets]);
        for &(t, c) in &self.raw {
            self.entries[self.cursor[t]] = c;
            self.cursor[t] += 1;
        }
    }
}

fn index_of_box(tracks: &[Track], id: Uuid) -> Option<usize> {
    if id.is_nil() {
        return None;
    }
    tracks.iter().position(|t| t.box_id() == id)
}
