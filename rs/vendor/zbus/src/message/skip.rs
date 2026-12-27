// ZONUS PATCH: a new file (vendor/README.md).

//! Skips the value of a header field zbus doesn't know, whatever its type.

use serde::{
    Deserialize, Deserializer,
    de::{DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Visitor},
};
use zvariant::Signature;

/// A variant, read past. `serde`'s `IgnoredAny` alone isn't enough: for the handle of a file
/// descriptor `zvariant` looks the descriptor up, and fails when it hasn't come with the message.
pub(super) struct SkippedVariant;

impl<'de> Deserialize<'de> for SkippedVariant {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Skip(&Signature::Variant).deserialize(deserializer)?;
        Ok(Self)
    }
}

/// Reads past a value of this signature.
#[derive(Clone, Copy)]
struct Skip<'s>(&'s Signature);

impl<'de> DeserializeSeed<'de> for Skip<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        match self.0 {
            // The index of the descriptor, not looked up.
            #[cfg(unix)]
            Signature::Fd => u32::deserialize(deserializer).map(|_| ()),
            Signature::Variant | Signature::Array(_) | Signature::Structure(_) => {
                deserializer.deserialize_seq(self)
            }
            Signature::Dict { .. } => deserializer.deserialize_map(self),
            _ => IgnoredAny::deserialize(deserializer).map(|_| ()),
        }
    }
}

impl<'de> Visitor<'de> for Skip<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "a value of signature `{}`", self.0)
    }

    fn visit_seq<V: SeqAccess<'de>>(self, mut visitor: V) -> Result<(), V::Error> {
        match self.0 {
            Signature::Variant => {
                let signature = visitor
                    .next_element::<Signature>()?
                    .ok_or_else(|| V::Error::invalid_length(0, &self))?;
                visitor
                    .next_element_seed(Skip(&signature))?
                    .ok_or_else(|| V::Error::invalid_length(1, &self))
            }
            Signature::Array(item) => {
                while visitor.next_element_seed(Skip(item.signature()))?.is_some() {}
                Ok(())
            }
            Signature::Structure(fields) => {
                for (i, field) in fields.iter().enumerate() {
                    visitor
                        .next_element_seed(Skip(field))?
                        .ok_or_else(|| V::Error::invalid_length(i, &self))?;
                }
                Ok(())
            }
            _ => Err(V::Error::custom("not a sequence")),
        }
    }

    fn visit_map<V: MapAccess<'de>>(self, mut visitor: V) -> Result<(), V::Error> {
        let Signature::Dict { key, value } = self.0 else {
            return Err(V::Error::custom("not a dictionary"));
        };
        while visitor.next_key_seed(Skip(key.signature()))?.is_some() {
            visitor.next_value_seed(Skip(value.signature()))?;
        }
        Ok(())
    }
}
