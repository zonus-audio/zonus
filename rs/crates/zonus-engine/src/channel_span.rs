//! Which channels a send or a parent feed carries, and where they land (the C++
//! `engine/ChannelSpan.h`; multichannel-design §4.2). The render mixes by these, and the views that
//! show a mapping read the same ones.

/// `count` channels from the source's `src_first`, landing from the destination's `dst_first`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelSpan {
    pub src_first: i32,
    pub dst_first: i32,
    pub count: i32,
    /// ONE channel asked for: it fans out to the pair it lands on, through the send's pan.
    pub mono: bool,
    /// A pair folded into one channel of a mono hardware bus.
    pub fold: bool,
}

impl ChannelSpan {
    /// How many destination channels it reaches.
    pub fn reach(&self, dst_width: i32) -> i32 {
        if self.fold {
            1
        } else if self.mono {
            2.min(dst_width - self.dst_first)
        } else {
            self.count
        }
    }
}

/// `jlimit`: no assertion on the bounds' order.
fn limit(lo: i32, hi: i32, v: i32) -> i32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// What a send carries: `src_count` channels from `src_first` (0 = all from there) onto the
/// destination from `dst_first`, as many as fit. Mono because ONE channel was asked for.
pub fn send_span(
    src_first: i32,
    src_count: i32,
    dst_first: i32,
    src_width: i32,
    dst_width: i32,
) -> ChannelSpan {
    let mut s = ChannelSpan {
        src_first: limit(0, src_width, src_first),
        dst_first: limit(0, dst_width, dst_first),
        ..ChannelSpan::default()
    };
    let mut count = src_width - s.src_first;
    if src_count > 0 {
        count = count.min(src_count);
    }
    if count <= 0 || s.dst_first >= dst_width {
        return s;
    }
    s.mono = src_count == 1;
    s.count = if s.mono {
        1
    } else {
        count.min(dst_width - s.dst_first)
    };
    s
}

/// A hardware send: a send's rule, except onto a MONO bus, where a pick of two or more folds its
/// first pair into the one channel at half each.
pub fn hw_send_span(
    src_first: i32,
    src_count: i32,
    dst_first: i32,
    src_width: i32,
    bus_width: i32,
) -> ChannelSpan {
    let mut s = send_span(src_first, src_count, dst_first, src_width, bus_width);
    if bus_width != 1 || s.count <= 0 || s.mono {
        return s;
    }
    let picked = if src_count > 0 {
        src_count.min(src_width - s.src_first)
    } else {
        src_width - s.src_first
    };
    if picked >= 2 {
        s.count = 2;
        s.fold = true;
    }
    s
}

/// What reaches a track's parent or the master: `count` channels from `src_first` (0 = as many as
/// both have) landing from `dst_first`. One channel asked for lands on both sides of its pair.
pub fn parent_span(
    src_first: i32,
    dst_first: i32,
    count: i32,
    src_width: i32,
    dst_width: i32,
) -> ChannelSpan {
    let mut s = ChannelSpan {
        src_first: limit(0, src_width, src_first),
        dst_first: limit(0, dst_width, dst_first),
        ..ChannelSpan::default()
    };
    let mut n = (src_width - s.src_first).min(dst_width - s.dst_first);
    if count > 0 {
        n = n.min(count);
    }
    s.count = n.max(0);
    s.mono = count == 1 && s.count == 1;
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans() {
        let s = send_span(0, 0, 0, 2, 2);
        assert_eq!((s.count, s.mono, s.reach(2)), (2, false, 2));
        let m = send_span(3, 1, 0, 6, 2);
        assert_eq!((m.src_first, m.count, m.mono, m.reach(2)), (3, 1, true, 2));
        assert_eq!(send_span(0, 0, 2, 2, 2).count, 0, "nowhere to land");
        let f = hw_send_span(0, 0, 0, 2, 1);
        assert_eq!((f.count, f.fold, f.reach(1)), (2, true, 1));
        assert!(
            !hw_send_span(1, 1, 0, 2, 1).fold,
            "one channel onto a mono bus goes as it is"
        );
        let p = parent_span(2, 0, 0, 6, 2);
        assert_eq!((p.src_first, p.count, p.mono), (2, 2, false));
        assert!(parent_span(0, 0, 1, 2, 2).mono);
    }
}
