//! A plug-in scan that finds what a stand-in lacked brings it to life (C++
//! `Project::retryMissingDevices`, from `MainComponent::pluginsRescanned`): every stand-in is asked
//! for again, every real device is kept as it plays, and the boxes are not touched.

use std::cell::RefCell;
use std::rc::Rc;
use zonus_model::plugin::PluginRef;

use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::fake::FakeGain;
use zonus_plugin_api::{PluginInstance, PluginResult};

use crate::devices_fixture;
use devices_fixture::*;

/// The fixture's factory, plus `late.plugin` once a scan has found it.
struct Scanned {
    inner: FakeFactory,
    found: bool,
}

impl DeviceFactory for Scanned {
    fn create(&mut self, request: &DeviceRequest<'_>) -> PluginResult<Box<dyn PluginInstance>> {
        match request {
            DeviceRequest::Hosted { plugin } if self.found && plugin.id == "late.plugin" => {
                self.inner.asked.borrow_mut().push(plugin.id.clone());
                Ok(Box::new(FakeGain::new()))
            }
            _ => self.inner.create(request),
        }
    }
}

#[test]
fn a_retry_makes_the_stand_ins_again_and_keeps_every_real_device() {
    let (mut p, t) = project("retry-missing");
    let real = p.add_plugin_effect(t, &PluginRef::new("clap", "fake.gain", "Real"));
    let late = p.add_plugin_effect(t, &PluginRef::new("clap", "late.plugin", "Late"));
    let gone = p.add_plugin_effect(t, &PluginRef::new("clap", "never.plugin", "Never"));
    let asked = Rc::new(RefCell::new(Vec::new()));
    let mut rig = live_rig(FakeFactory {
        asked: Rc::clone(&asked),
        ..FakeFactory::default()
    });
    rig.handle.rebuild(&mut p).unwrap();
    let missing = |rig: &mut LiveRig| -> Vec<String> {
        let set = rig.handle.devices_mut().unwrap();
        set.missing().into_iter().map(|m| m.name).collect()
    };
    assert_eq!(missing(&mut rig), vec!["Late", "Never"]);
    let before = p.graph().fingerprint();

    // A scan found `late.plugin`.
    rig.handle.set_device_factory(Some(Box::new(Scanned {
        inner: FakeFactory {
            asked: Rc::clone(&asked),
            ..FakeFactory::default()
        },
        found: true,
    })));
    asked.borrow_mut().clear();
    assert_eq!(
        rig.handle.retry_missing_devices(&mut p),
        Ok(1),
        "one came back"
    );
    assert_eq!(
        missing(&mut rig),
        vec!["Never"],
        "the other is a stand-in again"
    );
    assert_eq!(
        *asked.borrow(),
        vec!["late.plugin".to_string(), "never.plugin".to_string()],
        "only the stand-ins were asked for again: the real device was kept"
    );
    {
        let mut set = rig.handle.devices_mut().unwrap();
        let alive = [real, late, gone].map(|d| set.get_mut(d).unwrap().instance_mut().is_some());
        assert_eq!(alive, [true, true, false]);
    }
    assert_eq!(p.graph().fingerprint(), before, "the boxes are untouched");

    asked.borrow_mut().clear();
    rig.handle.rebuild(&mut p).unwrap();
    assert!(
        asked.borrow().is_empty(),
        "a plain rebuild afterwards keeps the stand-in again: {:?}",
        asked.borrow()
    );
    assert_eq!(
        rig.handle.retry_missing_devices(&mut p),
        Ok(0),
        "nothing new found: none came back"
    );
}
