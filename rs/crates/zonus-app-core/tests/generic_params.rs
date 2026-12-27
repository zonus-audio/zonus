//! A plug-in with no editor shown as its parameters (C++ `GenericAudioProcessorEditor`).

use zonus_app_core::generic_params::param_rows;
use zonus_plugin_api::{ParamFlags, ParamId, ParamInfo};

fn param(id: u32, name: &str, flags: ParamFlags) -> ParamInfo {
    ParamInfo {
        id: ParamId(id),
        key: format!("p{id}"),
        name: name.into(),
        module: String::new(),
        min: -12.0,
        max: 12.0,
        default: 0.0,
        flags,
    }
}

#[test]
fn the_rows_are_the_parameters_a_person_can_move_with_their_values() {
    let shown = ParamFlags {
        automatable: true,
        ..ParamFlags::default()
    };
    let params = vec![
        param(0, "Gain", shown),
        param(
            1,
            "Meter",
            ParamFlags {
                read_only: true,
                ..shown
            },
        ),
        param(
            2,
            "",
            ParamFlags {
                hidden: true,
                ..shown
            },
        ),
        param(3, "", shown),
    ];
    let rows = param_rows(&params, &|p| (p.id.0 == 0).then_some(-6.0), &|_, v| {
        format!("{v:.1} dB")
    });
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        ["Gain", "p3"],
        "read-only and hidden ones left out, a nameless one keyed"
    );
    assert_eq!((rows[0].value, rows[0].text.as_str()), (-6.0, "-6.0 dB"));
    assert_eq!(rows[1].value, 0.0, "no answer: its default");
    assert_eq!((rows[0].min, rows[0].max), (-12.0, 12.0));
}
