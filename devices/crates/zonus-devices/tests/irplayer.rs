//! IR Player state and processing helpers shared by its tests.

use zonus_device_sdk::State;
use zonus_device_testkit::{Instance, Library, ParamEvent};
use zonus_devices::irplayer::impulse::{Impulse, KEY};

pub const B: usize = 512;

/// A state for the IR player holding `impulse` and `values`.
pub fn state_blob(impulse: &Impulse, values: &[(&str, f64)]) -> Vec<u8> {
    let mut state = State::new("irplayer");
    state.parameters = values.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
    state.extra.insert(KEY.into(), impulse.to_value());
    state.to_bytes()
}

/// Silence through `i` while the C++ swaps its convolver in and crossfades (16 blocks of 2 ms
/// sufficed in the probe; 40 are given).
pub fn settle(i: &mut Instance) {
    for _ in 0..40 {
        i.process(&[vec![0.0; B], vec![0.0; B]], &[]);
        i.idle();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// `blob` loaded into a new instance of `lib`, activated at `rate`, settled.
pub fn opened(lib: &Library, blob: &[u8], rate: f64) -> Instance {
    let mut i = lib
        .create(&zonus_device_sdk::plugin_id("irplayer"))
        .expect("an IR player");
    assert!(i.load_state(blob), "the state loads");
    i.activate(rate, B as u32);
    settle(&mut i);
    i
}

/// `input` through `i` a block at a time, `moves` (frame, parameter id, value) landing inside them.
pub fn run(i: &mut Instance, input: &[Vec<f32>], moves: &[(usize, u32, f64)]) -> Vec<Vec<f32>> {
    let n = input[0].len();
    let mut out = vec![Vec::with_capacity(n); input.len()];
    let mut at = 0;
    while at < n {
        let end = (at + B).min(n);
        let block: Vec<Vec<f32>> = input.iter().map(|c| c[at..end].to_vec()).collect();
        let events: Vec<ParamEvent> = moves
            .iter()
            .filter(|(f, _, _)| (at..end).contains(f))
            .map(|&(f, id, value)| ParamEvent {
                time: (f - at) as u32,
                id,
                value,
            })
            .collect();
        for (o, c) in out.iter_mut().zip(i.process(&block, &events)) {
            o.extend(c);
        }
        at = end;
    }
    out
}

/// The parameter `key`'s id in `i`.
pub fn id_of(i: &Instance, key: &str) -> u32 {
    i.params()
        .iter()
        .find(|p| p.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
        .id
}
