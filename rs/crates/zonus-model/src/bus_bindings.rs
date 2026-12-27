//! What this machine binds a bus NAME to (the C++ `AudioSettings` a `Project` pointed at): each
//! bound bus's combined channels -- the main device's first, then the satellites' -- in order. A
//! project carries bus names and widths so it travels; which channels a name is on is the
//! machine's, set by the app from its settings and never saved. The runtime resolves a track's
//! input bus and its hardware sends through it; a name with no binding (a missing bus, or one
//! whose device is absent) resolves to nothing, never to channels 0/1.

/// The bound busses, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusBindings {
    pub inputs: Vec<(String, Vec<i32>)>,
    pub outputs: Vec<(String, Vec<i32>)>,
}

impl BusBindings {
    /// The input bus `name`'s channels, when it is bound.
    pub fn input(&self, name: &str) -> Option<&[i32]> {
        find(&self.inputs, name)
    }

    /// The output bus `name`'s channels, when it is bound.
    pub fn output(&self, name: &str) -> Option<&[i32]> {
        find(&self.outputs, name)
    }
}

fn find<'a>(list: &'a [(String, Vec<i32>)], name: &str) -> Option<&'a [i32]> {
    list.iter()
        .find(|(n, c)| n == name && c.first().is_some_and(|c| *c >= 0))
        .map(|(_, c)| c.as_slice())
}
