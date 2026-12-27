//! FM Six: a six-operator phase-modulation synthesiser in the shape of the machine that defined the
//! 1980s. The arithmetic is `core`, the envelope generator `envelope`, a voice `voice`, the
//! parameters `params`, and `device` is what the host sees.

pub mod browser;
pub mod cards;
pub mod chain;
pub mod core;
pub mod device;
pub mod editor;
pub mod envelope;
pub mod envelope_edit;
pub mod filter;
pub mod lane;
pub mod lfo;
pub mod modulation;
pub mod modzone;
pub mod mts;
pub mod pads;
pub mod params;
pub mod params_ext;
pub mod rack;
pub mod randomise;
pub mod scope;
pub mod spectrum;
pub mod sysex;
pub mod title;
pub mod voice;
pub mod waves;
pub mod widgets;
