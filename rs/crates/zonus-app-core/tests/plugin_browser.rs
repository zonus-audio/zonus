//! The plug-in browser behind a "+" in the FX graph (C++ `PluginBrowser`, and
//! `MainComponent::showPluginBrowser`'s insert): one list of the built-in devices and the scanned
//! plug-ins, grouped, filtered as it is typed into, and the choice inserted where the "+" was.

use crate::fx_fixture::{project, registry};
use zonus_app_core::plugin_browser::{
    BrowserChoice, BrowserRow, HostedPlugin, PluginBrowser, insert_choice,
};
use zonus_box::Uuid;
use zonus_model::plugin::PluginRef;
use zonus_model::project::FxPlacement;
use zonus_model::schema::key;

fn by(vendor: &str, plugin: PluginRef) -> PluginRef {
    PluginRef {
        vendor: vendor.into(),
        ..plugin
    }
}

fn pro_q() -> PluginRef {
    by("FabFilter", PluginRef::new("vst3", "1A2B3C4D", "Pro-Q 3"))
}

fn hosted() -> Vec<HostedPlugin> {
    vec![
        HostedPlugin {
            plugin: pro_q(),
            format: "VST3".into(),
        },
        HostedPlugin {
            plugin: by(
                "FabFilter",
                PluginRef::new("clap", "com.fabfilter.q3", "Pro-Q 3"),
            ),
            format: "CLAP".into(),
        },
        HostedPlugin {
            plugin: by("  ", PluginRef::new("au", "aufx,oddd,Oddy", "Odd")),
            format: "AudioUnit".into(),
        },
    ]
}

/// What the rows say, headers in brackets, the selected entry starred.
fn shown(b: &PluginBrowser) -> Vec<String> {
    b.rows()
        .iter()
        .enumerate()
        .map(|(i, r)| match r {
            BrowserRow::Header(h) => format!("[{h}]"),
            BrowserRow::Entry { name, detail, .. } => format!(
                "{name} ({detail}){}",
                if b.selected() == Some(i) { " *" } else { "" }
            ),
        })
        .collect()
}

#[test]
fn built_ins_come_first_grouped_by_category_then_plug_ins_by_format_and_maker() {
    let b = PluginBrowser::new(&registry(), &hosted());
    assert_eq!(
        shown(&b),
        [
            "[Built-in \u{b7} Dynamics]",
            "Compressor (Dynamics) *",
            "[Built-in \u{b7} EQ]",
            "Parametric EQ (EQ)",
            "[Built-in \u{b7} Reverb]",
            "Plate (Reverb)",
            "[AudioUnit \u{b7} Unknown]",
            "Odd (AudioUnit)",
            "[CLAP \u{b7} FabFilter]",
            "Pro-Q 3 (CLAP)",
            "[VST3 \u{b7} FabFilter]",
            "Pro-Q 3 (VST3)",
        ],
        "two formats of one plug-in stay apart; the first entry selected so Return works at once"
    );
}

#[test]
fn typing_filters_by_name_group_or_detail_and_keeps_the_headings_of_what_matches() {
    let mut b = PluginBrowser::new(&registry(), &hosted());
    b.set_filter("  fab ");
    assert_eq!(
        shown(&b),
        [
            "[CLAP \u{b7} FabFilter]",
            "Pro-Q 3 (CLAP) *",
            "[VST3 \u{b7} FabFilter]",
            "Pro-Q 3 (VST3)",
        ]
    );
    b.set_filter("REVERB");
    assert_eq!(shown(&b), ["[Built-in \u{b7} Reverb]", "Plate (Reverb) *"]);
    b.set_filter("nothing like it");
    assert!(b.rows().is_empty());
    assert_eq!(
        b.empty_text().as_deref(),
        Some("Nothing matches \"nothing like it\"")
    );
    assert_eq!(b.chosen(), None, "nothing to choose");

    let none = PluginBrowser::new(&[], &[]);
    assert_eq!(
        none.empty_text().as_deref(),
        Some("No effects available. Scan for plug-ins, or install the device library.")
    );
    b.set_filter("");
    assert_eq!(b.empty_text(), None);
}

#[test]
fn a_filter_finds_what_is_there_with_the_punctuation_typed_around_it() {
    let hosted = vec![HostedPlugin {
        plugin: by("Zonus", PluginRef::new("vst3", "00", "Z-FX")),
        format: "VST3".into(),
    }];
    let mut b = PluginBrowser::new(&[], &hosted);
    let found = ["[VST3 \u{b7} Zonus]", "Z-FX (VST3) *"];
    b.set_filter("ZFX");
    assert_eq!(shown(&b), found, "no dash typed, none needed");
    b.set_filter("z fx");
    assert_eq!(shown(&b), found, "a space is punctuation too");
    b.set_filter("z-fx");
    assert_eq!(
        shown(&b),
        found,
        "and the text as it is written still works"
    );
    b.set_filter("zfx compressor");
    assert!(
        b.rows().is_empty(),
        "the rest of the text still has to be there"
    );
    b.set_filter("\u{2014}");
    assert!(
        b.rows().is_empty(),
        "a filter that is nothing to match on matches nothing"
    );
    b.set_filter("");
    assert_eq!(
        shown(&b),
        ["[VST3 \u{b7} Zonus]", "Z-FX (VST3) *"],
        "cleared, all back"
    );
}

#[test]
fn the_arrows_step_over_headings_and_stop_at_the_ends() {
    let mut b = PluginBrowser::new(&registry(), &hosted());
    assert_eq!(b.selected(), Some(1));
    b.step(1);
    assert_eq!(b.selected(), Some(3), "over the EQ heading");
    b.step(-1);
    b.step(-1);
    assert_eq!(b.selected(), Some(1), "stays on the first entry");
    for _ in 0..20 {
        b.step(1);
    }
    assert_eq!(b.selected(), Some(11), "stays on the last");
    assert_eq!(b.chosen(), Some(BrowserChoice::Hosted(pro_q())));
    b.select(0);
    assert_eq!(b.selected(), Some(11), "a heading is not selectable");
    b.select(5);
    assert_eq!(
        b.chosen(),
        Some(BrowserChoice::BuiltIn {
            device_id: "plate".into(),
            name: "Plate".into(),
        })
    );
}

#[test]
fn a_choice_is_inserted_where_the_plus_was_in_one_undo_step() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let eq = insert_choice(
        &mut p,
        t,
        &BrowserChoice::BuiltIn {
            device_id: "eq".into(),
            name: "Parametric EQ".into(),
        },
        comp,
        FxPlacement::SerialAfter,
        Uuid::nil(),
    );
    assert!(!eq.is_nil());
    assert_eq!(p.effect_ids(t), vec![comp, eq], "after the anchor");
    p.undo();
    assert_eq!(
        p.effect_ids(t),
        vec![comp],
        "one undo step takes it all back"
    );

    let plug = insert_choice(
        &mut p,
        t,
        &BrowserChoice::Hosted(pro_q()),
        Uuid::nil(),
        FxPlacement::SerialAfter,
        Uuid::nil(),
    );
    assert!(!plug.is_nil(), "a hosted plug-in's box, appended");
    assert_eq!(p.effect_ids(t), vec![comp, plug]);
    let named = p.graph().get_box(plug).map(|b| b.get(key::NAME).to_text());
    assert_eq!(named.as_deref(), Some("Pro-Q 3"));
}

#[test]
fn a_built_in_devices_category_is_read_from_its_description() {
    use zonus_app_core::preset_catalog::category_of_description as cat;
    assert_eq!(cat("Zonus Plate (Reverb)"), "Reverb");
    assert_eq!(
        cat("Zonus Amp (Guitar (Amps))"),
        "Guitar (Amps)",
        "the outer pair"
    );
    assert_eq!(cat("Zonus Gain"), "", "none said");
    assert_eq!(cat(""), "");
}
