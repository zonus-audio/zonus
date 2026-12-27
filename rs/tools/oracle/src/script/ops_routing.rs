//! The `routing` ops of the script runner: sends, the cue mix, send routing and the bus layouts.

use zonus_box::{Uuid, Value};
use zonus_model::bus_layout::LogicalBus;
use zonus_model::sendroute;

use super::*;

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_routing(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            // --- sends ---
            "addSend" => {
                let (t, target) = (self.track(op, "track")?, self.box_arg(op, "target")?);
                self.p.add_send(
                    t,
                    target,
                    num(op, "gain") as f32,
                    flag(op, "pre"),
                    num(op, "pan") as f32,
                    channels(op),
                );
            }
            "addHwSend" => {
                let t = self.track(op, "track")?;
                self.p.add_hw_send(
                    t,
                    &text(op, "bus"),
                    num(op, "gain") as f32,
                    flag(op, "pre"),
                    num(op, "pan") as f32,
                    channels(op),
                );
            }
            "removeSend" | "setSendGain" | "setSendPan" | "setSendTap" | "setSendMute"
            | "setSendPhase" | "setSendChannels" | "removeHwSend" | "setHwSendGain"
            | "setHwSendPan" | "setHwSendTap" | "setHwSendMute" | "setHwSendPhase"
            | "setHwSendChannels" => {
                let (t, i) = (self.track(op, "track")?, int(op, "index"));
                let p = &mut self.p;
                match name {
                    "removeSend" => p.remove_send(t, i),
                    "setSendGain" => p.set_send_gain(t, i, num(op, "value") as f32),
                    "setSendPan" => p.set_send_pan(t, i, num(op, "value") as f32),
                    "setSendTap" => p.set_send_tap(t, i, int(op, "value")),
                    "setSendMute" => p.set_send_mute(t, i, flag(op, "value")),
                    "setSendPhase" => p.set_send_phase(t, i, flag(op, "value")),
                    "setSendChannels" => p.set_send_channels(t, i, channels(op)),
                    "removeHwSend" => p.remove_hw_send(t, i),
                    "setHwSendGain" => p.set_hw_send_gain(t, i, num(op, "value") as f32),
                    "setHwSendPan" => p.set_hw_send_pan(t, i, num(op, "value") as f32),
                    "setHwSendTap" => p.set_hw_send_tap(t, i, int(op, "value")),
                    "setHwSendMute" => p.set_hw_send_mute(t, i, flag(op, "value")),
                    "setHwSendPhase" => p.set_hw_send_phase(t, i, flag(op, "value")),
                    _ => p.set_hw_send_channels(t, i, channels(op)),
                }
            }
            "setSendTapsInto" => {
                let t = self.track(op, "track")?;
                self.p.set_send_taps_into(t, int(op, "tap"));
            }
            "copyMainMixIntoSends" => {
                let t = self.track(op, "track")?;
                self.p.copy_main_mix_into_sends(t);
            }
            "addSendIfAllowed" => {
                let (t, target) = (self.track(op, "track")?, self.track(op, "target")?);
                sendroute::add_if_allowed(&mut self.p, t, target, flag(op, "pre"));
            }
            "addSendsIfAllowed" => {
                let mut routes = Vec::new();
                for r in op.get("routes").as_array().unwrap_or(&[]) {
                    let end = |i: usize| -> Result<Uuid, String> {
                        let pair = r.as_array().unwrap_or(&[]);
                        let t =
                            self.resolve(&pair.get(i).map(Value::to_text).unwrap_or_default())?;
                        if self.p.tracks().contains(&t) {
                            Ok(t)
                        } else {
                            Err("no track for a route".into())
                        }
                    };
                    routes.push((end(0)?, end(1)?));
                }
                sendroute::add_all_if_allowed(&mut self.p, &routes, flag(op, "pre"));
            }
            "setInputBusLayout" | "setOutputBusLayout" => {
                let busses: Vec<LogicalBus> = op
                    .get("busses")
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|b| LogicalBus {
                        name: text(b, "name"),
                        width: int(b, "width"),
                    })
                    .collect();
                if name == "setInputBusLayout" {
                    self.p.set_input_bus_layout(&busses);
                } else {
                    self.p.set_output_bus_layout(&busses);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
