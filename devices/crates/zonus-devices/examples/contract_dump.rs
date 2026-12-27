//! Prints contract lines in `DeviceContractRust.inc`'s format.
//!
//! - no argument, or a number `from`: FM Six's parameters from `from` on (0 without one), what an
//!   appended phase adds to the contract;
//! - a device id (`zfxchorus`): every parameter of that device of the bundle, the section a
//!   Rust-only device adds (its skew as the bundle's `ParamSpec::skew` gives it).
use zonus_device_sdk::ParamSpec;

fn line(key: &str, s: &ParamSpec, skew: f64) -> String {
    let mut line = format!(
        "  {} [{:.4}..{:.4} step {:.4} skew {:.4}] def {:.2}",
        key, s.min, s.max, s.step, skew, s.default
    );
    if !s.labels.is_empty() {
        line += &format!(" {{{}}}", s.labels.join(","));
    }
    line
}

fn main() {
    let arg = std::env::args().nth(1);
    if let Some(id) = arg.as_deref().filter(|a| a.parse::<usize>().is_err()) {
        let def = zonus_devices::DEVICES
            .iter()
            .find(|d| d.id == id)
            .unwrap_or_else(|| panic!("the bundle has no device {id}"));
        for s in def.params {
            println!("{}", line(s.key, s, s.skew()));
        }
        return;
    }
    let from: usize = arg.and_then(|a| a.parse().ok()).unwrap_or(0);
    for s in &zonus_devices::fm::params::PARAMS[from..] {
        let skew = match s.skew_centre {
            Some(c) => 0.5f64.ln() / ((c - s.min) / (s.max - s.min)).ln(),
            None => 1.0,
        };
        println!("{}", line(s.key, s, skew));
    }
}
