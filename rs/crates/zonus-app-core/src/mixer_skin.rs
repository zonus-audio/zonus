//! The mixer's skins (the C++ `MixerSkin`, `MixerSkinFactory`, `ModernMixerSkin` and
//! `AnalogMixerSkin`): a look and its layout metrics, chosen by the id `ui.json` keeps
//! (`mixerSkin`).
//!
//! A skin owns every pixel the mixer lays out, so the layout reads its `StripMetrics` and the
//! painters its `SkinLook`. The analog skins share one painter and differ only by palette; a
//! palette is theme colours under `zonus.mixer.<id>.*` (`zonus-app-ui`'s `mixer_skin_theme`), so a
//! new analog look is another entry here and another palette there -- no new drawing code.

/// Every pixel the mixer lays out for one strip (C++ `StripMetrics`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripMetrics {
    /// A track strip's width, and the master's.
    pub strip_width: i32,
    /// The panel's header band.
    pub header_h: i32,
    pub name_h: i32,
    pub pan_h: i32,
    /// The I/R/M/S row.
    pub btn_h: i32,
    /// Between the controls above and the fader, so +6 is not jammed under them.
    pub gap: i32,
    /// The gain and pan read-outs at the bottom, two lines.
    pub readout_h: i32,
    /// A stereo meter's column: the dB scale, two bars and the gain-reduction lane.
    pub meter_w: i32,
}

/// Which painter draws a skin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinLook {
    /// The flat look, from the app's theme.
    Modern,
    /// A console module, from the skin's palette.
    Analog,
}

/// One skin: its id (stored), its name (the menu's), its painter and its metrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixerSkin {
    pub id: &'static str,
    pub name: &'static str,
    pub look: SkinLook,
    pub metrics: StripMetrics,
}

impl MixerSkin {
    /// The header band's caption: an analog skin names itself, as C++ does.
    pub fn header_label(&self) -> String {
        match self.look {
            SkinLook::Modern => "  MIXER".into(),
            SkinLook::Analog => format!("  MIXER  -  {}", self.name.to_uppercase()),
        }
    }

    /// The narrowest a meter bar is drawn.
    pub fn min_bar_width(&self) -> i32 {
        min_bar_width(self.look)
    }
}

/// The narrowest a meter bar is drawn on `look`: the analog bargraph keeps 3 px.
pub fn min_bar_width(look: SkinLook) -> i32 {
    match look {
        SkinLook::Modern => 2,
        SkinLook::Analog => 3,
    }
}

/// Modern: the struct's defaults, widened for the meter's scale and gain-reduction lane.
const MODERN: StripMetrics = StripMetrics {
    strip_width: 104,
    header_h: 20,
    name_h: 16,
    pan_h: 40,
    btn_h: 20,
    gap: 10,
    readout_h: 30,
    meter_w: 38,
};

/// The analog console module: chunkier, with room for a legible scale and a bargraph.
const ANALOG: StripMetrics = StripMetrics {
    strip_width: 116,
    header_h: 22,
    name_h: 18,
    pan_h: 46,
    btn_h: 22,
    gap: 12,
    readout_h: 30,
    meter_w: 48,
};

const SKINS: [MixerSkin; 4] = [
    MixerSkin {
        id: "modern",
        name: "Modern",
        look: SkinLook::Modern,
        metrics: MODERN,
    },
    MixerSkin {
        id: "consoleE",
        name: "Console E",
        look: SkinLook::Analog,
        metrics: ANALOG,
    },
    MixerSkin {
        id: "vintage73",
        name: "Vintage 73",
        look: SkinLook::Analog,
        metrics: ANALOG,
    },
    MixerSkin {
        id: "punch",
        name: "Punch",
        look: SkinLook::Analog,
        metrics: ANALOG,
    },
];

/// Every skin, in the menu's order (C++ `MixerSkinFactory::available`).
pub fn available() -> &'static [MixerSkin] {
    &SKINS
}

/// The skin `id` names; Modern for any other (C++ `MixerSkinFactory::create`).
pub fn by_id(id: &str) -> &'static MixerSkin {
    SKINS.iter().find(|s| s.id == id).unwrap_or(&SKINS[0])
}
