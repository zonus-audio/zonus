//! The two or three facts a Logic package keeps in property lists beside its `ProjectData`: which
//! alternative is open, what saved it, its sample rate. Only the binary form Logic writes and only
//! the top dictionary's plain values; anything else reads as absent.

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Scalar {
    Number(f64),
    Text(String),
}

fn big_endian(b: &[u8]) -> usize {
    b.iter()
        .fold(0usize, |n, v| n.wrapping_shl(8) | usize::from(*v))
}

struct Reader<'a> {
    data: &'a [u8],
    offset_size: usize,
    ref_size: usize,
    table: usize,
    count: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let trailer = data.len().checked_sub(32)?;
        if !data.starts_with(b"bplist00") {
            return None;
        }
        let r = Self {
            data,
            offset_size: usize::from(data[trailer + 6]),
            ref_size: usize::from(data[trailer + 7]),
            count: big_endian(&data[trailer + 8..trailer + 16]),
            table: big_endian(&data[trailer + 24..trailer + 32]),
        };
        ((1..=8).contains(&r.offset_size) && (1..=8).contains(&r.ref_size)).then_some(r)
    }

    fn slice(&self, at: usize, len: usize) -> Option<&'a [u8]> {
        self.data.get(at..at.checked_add(len)?)
    }

    fn offset_of(&self, object: usize) -> Option<usize> {
        if object >= self.count {
            return None;
        }
        let at = self
            .table
            .checked_add(object.checked_mul(self.offset_size)?)?;
        self.slice(at, self.offset_size).map(big_endian)
    }

    /// An object's marker, how many of its things follow and where they begin.
    fn head(&self, object: usize) -> Option<(u8, usize, usize)> {
        let at = self.offset_of(object)?;
        let marker = *self.data.get(at)?;
        let nibble = usize::from(marker & 0x0f);
        let counted = matches!(marker >> 4, 0x4..=0xd);
        if !counted || nibble != 0x0f {
            return Some((marker, nibble, at + 1));
        }
        // A count of 15 and more is an integer object of its own.
        let width = 1usize << (self.data.get(at + 1)? & 0x07);
        let count = big_endian(self.slice(at + 2, width.min(8))?);
        Some((marker, count, at + 2 + width))
    }

    fn scalar(&self, object: usize) -> Option<Scalar> {
        let (marker, n, at) = self.head(object)?;
        Some(match marker >> 4 {
            0x0 if marker == 0x08 || marker == 0x09 => {
                Scalar::Number(f64::from(u8::from(marker == 0x09)))
            }
            0x1 if n <= 3 => Scalar::Number(big_endian(self.slice(at, 1 << n)?) as f64),
            0x2 if n == 2 => {
                let b: [u8; 4] = self.slice(at, 4)?.try_into().ok()?;
                Scalar::Number(f64::from(f32::from_be_bytes(b)))
            }
            0x2 if n == 3 => {
                let b: [u8; 8] = self.slice(at, 8)?.try_into().ok()?;
                Scalar::Number(f64::from_be_bytes(b))
            }
            0x5 => Scalar::Text(String::from_utf8_lossy(self.slice(at, n)?).into_owned()),
            0x6 => {
                let units: Vec<u16> = (self.slice(at, n.checked_mul(2)?)?)
                    .chunks_exact(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                Scalar::Text(String::from_utf16_lossy(&units))
            }
            _ => return None,
        })
    }
}

/// The plain value the top dictionary holds under `key`.
pub(super) fn value(data: &[u8], key: &str) -> Option<Scalar> {
    let r = Reader::new(data)?;
    let top = big_endian(&data[data.len() - 16..data.len() - 8]);
    let (marker, count, at) = r.head(top)?;
    if marker >> 4 != 0xd {
        return None;
    }
    let refs = r.slice(at, count.checked_mul(2)?.checked_mul(r.ref_size)?)?;
    let object = |i: usize| big_endian(&refs[i * r.ref_size..(i + 1) * r.ref_size]);
    (0..count)
        .find(|i| r.scalar(object(*i)) == Some(Scalar::Text(key.into())))
        .and_then(|i| r.scalar(object(count + i)))
}

pub(super) fn number(data: &[u8], key: &str) -> Option<f64> {
    match value(data, key)? {
        Scalar::Number(n) => Some(n),
        Scalar::Text(_) => None,
    }
}

pub(super) fn text(data: &[u8], key: &str) -> Option<String> {
    match value(data, key)? {
        Scalar::Text(t) => Some(t),
        Scalar::Number(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `{ActiveVariant: 1, LastSavedFrom: "Logic Pro X 10.4.1", SampleRate: 44100.0}`, laid out as
    /// macOS writes a binary property list.
    fn sample() -> Vec<u8> {
        let objects: Vec<Vec<u8>> = vec![
            vec![0xd3, 1, 2, 3, 4, 5, 6],
            [&[0x5d][..], b"ActiveVariant"].concat(),
            [&[0x5d][..], b"LastSavedFrom"].concat(),
            [&[0x5a][..], b"SampleRate"].concat(),
            vec![0x10, 1],
            [&[0x5f, 0x10, 18][..], b"Logic Pro X 10.4.1"].concat(),
            [&[0x23][..], &44100.0f64.to_be_bytes()].concat(),
        ];
        let mut out = b"bplist00".to_vec();
        let mut table = Vec::new();
        for o in &objects {
            table.push(out.len() as u8);
            out.extend(o);
        }
        let table_at = out.len() as u64;
        out.extend(&table);
        out.extend([0, 0, 0, 0, 0, 0, 1, 1]);
        for n in [objects.len() as u64, 0, table_at] {
            out.extend(n.to_be_bytes());
        }
        out
    }

    #[test]
    fn a_binary_property_list_answers_its_top_values() {
        let p = sample();
        assert_eq!(number(&p, "ActiveVariant"), Some(1.0));
        assert_eq!(
            text(&p, "LastSavedFrom").as_deref(),
            Some("Logic Pro X 10.4.1")
        );
        assert_eq!(number(&p, "SampleRate"), Some(44100.0));
        assert_eq!(number(&p, "Missing"), None);
    }

    #[test]
    fn a_damaged_property_list_reads_as_absent() {
        let p = sample();
        for cut in 0..p.len() {
            let _ = value(&p[..cut], "SampleRate");
            let mut bad = p.clone();
            bad[cut] = 0xff;
            let _ = value(&bad, "SampleRate");
        }
        assert_eq!(value(b"<?xml version=\"1.0\"?>", "SampleRate"), None);
    }
}
