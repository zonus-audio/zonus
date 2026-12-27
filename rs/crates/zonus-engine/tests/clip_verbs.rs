//! The clip verbs that rest on a clip's audio, the runtime's answer and the model's edit together
//! (C++ `Tests_Clips` "normalize" and "glue", `Tests_Multichannel` "Explode to Tracks" and "glue is
//! as wide as what its clips PLAY"). The clips play media files in the project's media folder, as
//! every clip does; nothing is hand-built.

use std::path::{Path, PathBuf};

use zonus_box::Uuid;
use zonus_engine::buffer::AudioBuffer;
use zonus_engine::clip_audio;
use zonus_engine::runtime::{BuildOptions, build_tracks};
use zonus_engine::runtime_clips::MediaCache;
use zonus_engine::track::Track;
use zonus_model::clip_channel_modes;
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::key;
use zonus_wav::{SampleFormat, WavSpec};

const RATE: f64 = 48000.0;

fn opts() -> BuildOptions {
    BuildOptions {
        sample_rate: RATE,
        block: 256,
        final_quality: false,
    }
}

/// Channel `ch` of a tagged file holds this value throughout.
fn tag(ch: usize) -> f32 {
    0.05 * (ch + 1) as f32
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0e-3
}

struct Fixture {
    dir: PathBuf,
    p: Project,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("zonus-clip-verbs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("media")).unwrap();
    let mut p = Project::new();
    p.set_sample_rate(RATE);
    p.set_media_folders(&dir.join("media"), &dir.join("peaks"));
    Fixture { dir, p }
}

impl Fixture {
    /// A file of `channels`, `len` frames each, named `name`.
    fn media(&self, name: &str, channels: &[Vec<f32>]) -> String {
        let spec = WavSpec {
            channels: channels.len() as u16,
            sample_rate: RATE as u32,
            format: SampleFormat::Float32,
        };
        let views: Vec<&[f32]> = channels.iter().map(Vec::as_slice).collect();
        zonus_wav::write_file(self.media_dir().join(name), spec, None, &views).unwrap();
        name.to_string()
    }

    fn tagged(&self, name: &str, channels: usize, len: usize) -> String {
        let chans: Vec<Vec<f32>> = (0..channels).map(|c| vec![tag(c); len]).collect();
        self.media(name, &chans)
    }

    fn media_dir(&self) -> &Path {
        self.p.media_dir().unwrap()
    }

    fn peaks_dir(&self) -> &Path {
        self.p.peaks_dir().unwrap()
    }

    fn clip(&mut self, track: Uuid, name: &str, media: &str, start: i64, len: i64) -> Uuid {
        let input = ClipInput {
            name: name.into(),
            start,
            length: len,
            source_rate: RATE,
            media: media.into(),
            ..ClipInput::default()
        };
        self.p.add_clip(track, &input, "")
    }

    fn tracks(&mut self) -> Vec<Track> {
        build_tracks(&mut self.p, &opts())
    }

    fn peak(&mut self, clip: Uuid) -> Option<f32> {
        clip_audio::clip_window_peak(&mut self.p, clip, &opts(), &mut MediaCache::default())
    }

    fn channels(&mut self, clip: Uuid) -> usize {
        clip_audio::clip_source_channels(&mut self.p, clip, &opts(), &mut MediaCache::default())
            .unwrap_or(0)
    }

    /// The runtime's render, written as media, and the model's glue: what the app does.
    fn glue(&mut self, track: Uuid, clips: &[Uuid]) -> Uuid {
        let Some(r) = clip_audio::render_clips(
            &mut self.p,
            track,
            clips,
            &opts(),
            &mut MediaCache::default(),
        ) else {
            return Uuid::nil();
        };
        let dir = self.media_dir().to_path_buf();
        let peaks = self.peaks_dir().to_path_buf();
        let file = clip_audio::write_media(&dir, &peaks, &r.audio, RATE, "").unwrap();
        self.p.glue_clips(track, clips, &file, r.start)
    }

    fn gain(&self, clip: Uuid) -> f32 {
        self.p
            .graph()
            .get_box(clip)
            .unwrap()
            .get(key::GAIN)
            .to_double() as f32
    }

    fn explode(&mut self, clips: &[Uuid]) -> Vec<Uuid> {
        let with: Vec<(Uuid, usize)> = clips.iter().map(|c| (*c, self.channels(*c))).collect();
        self.p.explode_clips_to_tracks(&with)
    }
}

fn names(p: &Project) -> String {
    p.tracks()
        .iter()
        .map(|t| p.track_name(*t))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn normalize_sets_the_gain_so_the_peak_hits_0_dbfs_and_undoes() {
    let mut f = fixture("normalize");
    let t = f.p.add_track("T", Uuid::nil());
    let m = f.media("n.wav", &[vec![0.5; 100]]);
    let id = f.clip(t, "n", &m, 0, 100);
    let peak = f.peak(id);
    f.p.normalize_clip(id, peak.unwrap_or(0.0));
    assert!(near(f.gain(id), 2.0), "peak {peak:?}, gain {}", f.gain(id));
    f.p.undo();
    assert!(
        near(f.gain(id), 1.0),
        "undo restores the gain: {}",
        f.gain(id)
    );
}

#[test]
fn normalize_reads_the_played_channel_not_the_loudest_one_in_the_file() {
    let mut f = fixture("normalize-channel");
    let t = f.p.add_track("T", Uuid::nil());
    let m = f.tagged("six.wav", 6, 1000);
    let id = f.clip(t, "poly", &m, 0, 1000);
    f.p.set_clip_channel_mode(id, clip_channel_modes::SINGLE, 1);
    let peak = f.peak(id);
    f.p.normalize_clip(id, peak.unwrap_or(0.0));
    assert!(
        (f.gain(id) - 1.0 / tag(1)).abs() < 1.0e-3,
        "gain {}, expected {} (peak {peak:?})",
        f.gain(id),
        1.0 / tag(1)
    );
}

#[test]
fn glue_consolidates_two_clips_with_a_gap_and_undoes() {
    let mut f = fixture("glue-gap");
    let t = f.p.add_track("T", Uuid::nil());
    let a = f.media("a.wav", &[vec![0.5; 1000]]);
    let b = f.media("b.wav", &[vec![-0.5; 1000]]);
    let ida = f.clip(t, "a", &a, 0, 1000);
    let idb = f.clip(t, "b", &b, 2000, 1000);
    let glued = f.glue(t, &[ida, idb]);
    assert!(
        !glued.is_nil() && f.p.clip_ids(t) == vec![glued],
        "one clip: {:?}",
        f.p.clip_ids(t)
    );
    let tracks = f.tracks();
    let c = &tracks[0].clips()[0];
    assert_eq!(
        (c.start_sample(), c.length_samples()),
        (0, 3000),
        "the glued span"
    );
    let audio = c.audio().expect("read whole");
    let got = (audio[0][500], audio[0][1500], audio[0][2500]);
    assert!(
        near(got.0, 0.5) && near(got.1, 0.0) && near(got.2, -0.5),
        "clip A, the gap, clip B: {got:?}"
    );
    f.p.undo();
    assert_eq!(
        f.p.clip_ids(t),
        vec![ida, idb],
        "undo restores the two originals"
    );
}

/// C++ `writeWfcSidecar`: glued audio gets its peak summary beside it, in `peaks/`, the shape of
/// what was written -- the arrangement draws a clip's waveform only from that summary.
#[test]
fn glued_media_has_its_peak_summary_beside_it() {
    let mut f = fixture("glue-wfc");
    let t = f.p.add_track("T", Uuid::nil());
    let a = f.tagged("a.wav", 2, 1000);
    let b = f.tagged("b.wav", 2, 1000);
    let ida = f.clip(t, "a", &a, 0, 1000);
    let idb = f.clip(t, "b", &b, 1000, 1000);
    let glued = f.glue(t, &[ida, idb]);
    let media =
        f.p.graph()
            .get_box(glued)
            .unwrap()
            .get(key::MEDIA)
            .to_text();
    let stem = Path::new(&media)
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let wfc = f.peaks_dir().join(format!("{stem}.wfc"));
    let bytes = std::fs::read(&wfc).unwrap_or_else(|e| panic!("{}: {e}", wfc.display()));
    let mut peaks = zonus_media::peaks::WaveformPeaks::from_bytes(&bytes).expect("a summary");
    assert_eq!(peaks.channels(), 2, "both channels summarised");
    assert!(
        peaks.adopt_for_source(2, 2000),
        "the shape of the 2000 frames written"
    );
}

#[test]
fn glue_takes_the_leftmost_colour_and_bakes_each_gain_in() {
    let mut f = fixture("glue-gain");
    let t = f.p.add_track("T", Uuid::nil());
    let a = f.media("a.wav", &[vec![1.0; 1000]]);
    let b = f.media("b.wav", &[vec![1.0; 1000]]);
    let ida = f.clip(t, "a", &a, 0, 1000);
    let idb = f.clip(t, "b", &b, 1000, 1000);
    f.p.set_clip_colour(ida, 0xff44_5566);
    f.p.set_clip_gain(ida, 0.5);
    f.p.set_clip_gain(idb, 2.0);
    // The selection reversed: still the leftmost.
    let glued = f.glue(t, &[idb, ida]);
    assert!(!glued.is_nil() && f.p.clip_ids(t).len() == 1);
    let tracks = f.tracks();
    let c = &tracks[0].clips()[0];
    assert_eq!(c.colour_argb(), 0xff44_5566, "the leftmost clip's colour");
    assert_eq!(c.name(), "a", "and its name");
    assert!(near(c.gain(), 1.0), "unity gain: {}", c.gain());
    let audio = c.audio().expect("read whole");
    assert!(
        near(audio[0][500], 0.5) && near(audio[0][1500], 2.0),
        "left at 0.5, right at 2.0 -- above 0 dBFS, kept: {} {}",
        audio[0][500],
        audio[0][1500]
    );
}

#[test]
fn glue_is_as_wide_as_what_its_clips_play() {
    let mut f = fixture("glue-width");
    let t = f.p.add_track("Glue", Uuid::nil());
    let m = f.tagged("six.wav", 6, 500);
    let ids: Vec<Uuid> = (0..2)
        .map(|i| {
            let id = f.clip(t, "g", &m, i * 500, 500);
            f.p.set_clip_channel_mode(id, clip_channel_modes::SINGLE, 4);
            id
        })
        .collect();
    f.glue(t, &ids);
    let tracks = f.tracks();
    assert_eq!(tracks[0].clips().len(), 1, "two clips glue into one");
    let c = &tracks[0].clips()[0];
    let audio = c.audio().expect("read whole");
    assert!(
        c.num_channels() == 1 && near(audio[0][100], tag(4)),
        "two clips playing channel 5 glue to ONE channel holding it: {} channels, {}",
        c.num_channels(),
        audio[0][100]
    );
}

#[test]
fn glue_of_one_clip_does_nothing() {
    let mut f = fixture("glue-one");
    let t = f.p.add_track("T", Uuid::nil());
    let a = f.media("a.wav", &[vec![0.5; 100]]);
    let ida = f.clip(t, "a", &a, 0, 100);
    assert!(f.glue(t, &[ida]).is_nil() && f.p.clip_ids(t) == vec![ida]);
}

#[test]
fn a_six_channel_clip_explodes_to_six_tracks_after_its_own_in_its_folder() {
    let mut f = fixture("explode");
    let folder = f.p.add_track("Session", Uuid::nil());
    let source = f.p.add_track("Recorder", folder);
    f.p.add_track("After", Uuid::nil());
    let m = f.tagged("poly.wav", 6, 1000);
    let id = f.clip(source, "poly", &m, 2000, 1000);
    f.p.set_clip_gain(id, 0.5);

    let created = f.explode(&[id]);
    assert_eq!(
        (created.len(), f.p.tracks().len()),
        (6, 9),
        "six clips, nine tracks"
    );
    assert_eq!(
        names(&f.p),
        "Session,Recorder,poly ch 1,poly ch 2,poly ch 3,poly ch 4,poly ch 5,poly ch 6,After"
    );
    let ids = f.p.tracks();
    let mut tracks = f.tracks();
    for ch in 0..6 {
        let tid = ids[2 + ch];
        assert_eq!(f.p.parent_of(tid), folder, "track {} in the folder", ch + 1);
        let t = tracks.iter_mut().find(|t| t.box_id() == tid).unwrap();
        assert_eq!(t.clips().len(), 1);
        let c = &mut t.clips_mut()[0];
        let b = f.p.graph().get_box(c.box_id()).unwrap();
        assert_eq!(
            (
                b.get(key::CHANNEL_MODE).to_int(),
                b.get(key::CHANNEL_INDEX).to_int(),
                b.get(key::MEDIA).to_text(),
                c.start_sample(),
                c.length_samples(),
            ),
            (clip_channel_modes::SINGLE, ch as i32, m.clone(), 2000, 1000),
            "track {} plays channel {} of the SAME media at the same place",
            ch + 1,
            ch + 1
        );
        let mut dest = AudioBuffer::new(2, 256);
        c.render_into(&mut dest, 2000, 256);
        let got = (dest.channel(0)[100], dest.channel(1)[100]);
        assert!(
            near(got.0, tag(ch) * 0.5) && near(got.1, tag(ch) * 0.5),
            "track {} sounds like its channel at the clip's gain: {got:?}, want {}",
            ch + 1,
            tag(ch) * 0.5
        );
    }
    let muted = |p: &Project| p.graph().get_box(id).unwrap().get(key::MUTED).to_bool();
    assert!(muted(&f.p), "the original stays, muted");
    f.p.undo();
    assert!(
        f.p.tracks().len() == 3 && !muted(&f.p),
        "one undo takes the whole explode back: {} tracks",
        f.p.tracks().len()
    );

    let mono = f.p.add_track("Mono", Uuid::nil());
    let mm = f.tagged("mono.wav", 1, 500);
    let mono_id = f.clip(mono, "m", &mm, 0, 500);
    assert!(
        f.explode(&[mono_id]).is_empty() && f.p.tracks().len() == 4,
        "a mono clip has nothing to explode: {} tracks",
        f.p.tracks().len()
    );
}

#[test]
fn two_clips_explode_after_their_own_tracks_as_one_undo_step() {
    let mut f = fixture("explode-two");
    let a = f.p.add_track("A", Uuid::nil());
    let b = f.p.add_track("B", Uuid::nil());
    let ma = f.tagged("a.wav", 2, 500);
    let mb = f.tagged("b.wav", 3, 500);
    let ida = f.clip(a, "a", &ma, 0, 500);
    let idb = f.clip(b, "b", &mb, 0, 500);
    let created = f.explode(&[ida, idb]);
    assert_eq!(created.len(), 5);
    assert_eq!(names(&f.p), "A,a ch 1,a ch 2,B,b ch 1,b ch 2,b ch 3");
    f.p.undo();
    assert_eq!(f.p.tracks().len(), 2, "one undo takes both back");
}

use crate::devices_fixture;

#[test]
fn the_live_handle_answers_for_the_clips_it_plays() {
    let mut f = fixture("handle");
    let t = f.p.add_track("T", Uuid::nil());
    let a = f.media("a.wav", &[vec![0.5; 1000], vec![0.25; 1000]]);
    let ida = f.clip(t, "a", &a, 0, 1000);
    let idb = f.clip(t, "b", &a, 1000, 1000);
    let mut rig = devices_fixture::live_rig(devices_fixture::FakeFactory::default());
    rig.handle.rebuild(&mut f.p).unwrap();
    let h = &rig.handle;
    assert_eq!(h.clip_window_peak(&mut f.p, ida), Some(0.5), "the peak");
    assert_eq!(
        h.clip_source_channels(&mut f.p, ida),
        Some(2),
        "the channels"
    );
    let r = h.render_clips(&mut f.p, t, &[ida, idb]).expect("a render");
    assert_eq!(
        (r.start, r.audio.num_channels(), r.audio.num_samples()),
        (0, 2, 2000),
        "the span, as wide as the clips play"
    );
    assert_eq!(
        h.clip_window_peak(&mut f.p, Uuid::new_v4()),
        None,
        "no such clip"
    );
}

/// Flatten Comps (C++ `flattenCompGroups`): each comp rendered over its region as it plays -- the
/// map's lanes in turn, as wide as its widest take and never narrower than two -- written as media
/// and put back as one clip named "Comp" per comp, the comps and their takes gone, all one undo
/// step.
#[test]
fn flatten_renders_each_comp_as_it_plays_and_replaces_it_in_one_step() {
    use zonus_model::timeline::CompSegment;
    let mut f = fixture("flatten");
    let t = f.p.add_track("Vox", Uuid::nil());
    let len = 8000i64;
    let (a, b) = (
        f.media("a.wav", &[vec![0.5; len as usize]]),
        f.media("b.wav", &[vec![0.25; len as usize]]),
    );
    let cg = f.p.add_comp_group(t, 1000, len);
    for (media, lane) in [(&a, 0), (&b, 1)] {
        let take = f.p.add_take(cg, media, 0, len, "take", lane);
        f.p.graph_mut().set(take, key::MEDIA, media.as_str());
    }
    let seg = |from, to, lane| CompSegment { from, to, lane };
    f.p.set_comp_segments(cg, &[seg(1000, 5000, 0), seg(5000, 9000, 1)]);
    f.p.graph_mut().clear_history();

    let renders = clip_audio::render_comp_groups(&mut f.p, t, &opts(), &mut MediaCache::default());
    assert_eq!(renders.len(), 1, "one comp, one render");
    let r = &renders[0];
    let got = (
        r.start,
        r.audio.num_channels(),
        r.audio.num_samples(),
        r.audio.channel(0)[1000],
        r.audio.channel(0)[7000],
    );
    assert_eq!(
        got,
        (1000, 2, len as usize, 0.5, 0.25),
        "its region, two channels from mono takes, lane 0 then lane 1"
    );

    // A comp of four-channel takes renders four channels.
    let wide_track = f.p.add_track("Wide", Uuid::nil());
    let wide = f.tagged("wide.wav", 4, len as usize);
    let wcg = f.p.add_comp_group(wide_track, 0, len);
    let take = f.p.add_take(wcg, &wide, 0, len, "take", 0);
    f.p.graph_mut().set(take, key::MEDIA, wide.as_str());
    f.p.graph_mut().clear_history();
    let w =
        clip_audio::render_comp_groups(&mut f.p, wide_track, &opts(), &mut MediaCache::default());
    assert_eq!(
        w.iter().map(|r| r.audio.num_channels()).collect::<Vec<_>>(),
        [4],
        "as wide as its widest take"
    );

    let (dir, peaks) = (f.media_dir().to_path_buf(), f.peaks_dir().to_path_buf());
    let baked: Vec<_> = renders
        .iter()
        .map(|r| {
            (
                clip_audio::write_media(&dir, &peaks, &r.audio, RATE, "").unwrap(),
                r.start,
            )
        })
        .collect();
    let made = f.p.flatten_comp_groups(t, &baked);
    assert_eq!(made.len(), 1);
    let tc = f.p.time_conv();
    let clip = f.p.graph().get_box(made[0]).unwrap();
    let placed = (
        clip.get(key::NAME).to_text(),
        zonus_model::boxtime::start(clip, &tc),
        zonus_model::boxtime::length(clip, &tc),
    );
    assert_eq!(placed, ("Comp".to_string(), 1000, len));
    assert!(f.p.comp_group_ids(t).is_empty(), "the comp is gone");
    f.p.undo();
    assert_eq!(
        (f.p.comp_group_ids(t), f.p.clip_ids(t).len()),
        (vec![cg], 0),
        "one undo step brings the comp back and takes the clip away"
    );
}
