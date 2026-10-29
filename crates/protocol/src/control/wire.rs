//! Little-endian body writer and reader shared by the codec and the typed
//! bodies, built on `byteorder`.

use std::io::{self, Cursor, Read, Write};

use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};

use super::codec::ControlError;

/// Unwraps the result of a write to a `Vec<u8>`.
///
/// Writing to a `Vec<u8>` never returns an error, so this is the only place
/// where the encoder would panic, and it is unreachable for any input.
pub(crate) fn infallible(result: io::Result<()>) {
    result.expect("writing to a Vec<u8> cannot fail");
}

/// Builds a little-endian body in a `Vec<u8>` using `byteorder`.
pub(crate) struct BodyWriter(Vec<u8>);

impl BodyWriter {
    pub(crate) fn new() -> Self {
        Self(Vec::new())
    }

    pub(crate) fn bytes(mut self, bytes: &[u8]) -> Self {
        infallible(self.0.write_all(bytes));
        self
    }

    pub(crate) fn u8(mut self, value: u8) -> Self {
        infallible(self.0.write_u8(value));
        self
    }

    pub(crate) fn u16(mut self, value: u16) -> Self {
        infallible(self.0.write_u16::<LittleEndian>(value));
        self
    }

    pub(crate) fn u32(mut self, value: u32) -> Self {
        infallible(self.0.write_u32::<LittleEndian>(value));
        self
    }

    pub(crate) fn i32(mut self, value: i32) -> Self {
        infallible(self.0.write_i32::<LittleEndian>(value));
        self
    }

    /// The finished body bytes.
    pub(crate) fn into_inner(self) -> Vec<u8> {
        self.0
    }

    /// Writes a one-byte length prefix followed by the UTF-8 bytes.
    pub(crate) fn string(self, value: &str, max: usize) -> Result<Self, ControlError> {
        self.short_bytes(value.as_bytes(), max)
    }

    /// Writes a one-byte length prefix followed by raw bytes, which need not be
    /// UTF-8 on their own (a `LOG` part may end inside a character).
    pub(crate) fn short_bytes(self, value: &[u8], max: usize) -> Result<Self, ControlError> {
        let len = u8::try_from(value.len())
            .ok()
            .filter(|&len| usize::from(len) <= max);

        match len {
            Some(len) => Ok(self.u8(len).bytes(value)),
            None => Err(ControlError::StringTooLong {
                max,
                actual: value.len(),
            }),
        }
    }
}

/// Reads a body with `byteorder` over a [`Cursor`]. Every short read becomes
/// `BadBody`, so untrusted input never panics.
pub(crate) struct BodyReader<'a>(Cursor<&'a [u8]>);

impl<'a> BodyReader<'a> {
    pub(crate) fn new(body: &'a [u8]) -> Self {
        Self(Cursor::new(body))
    }

    /// Maps a failed read to the typed error.
    pub(crate) fn short<T>(result: io::Result<T>) -> Result<T, ControlError> {
        result.map_err(|_| ControlError::BadBody("body too short"))
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], ControlError> {
        let mut bytes = [0u8; N];
        Self::short(self.0.read_exact(&mut bytes))?;
        Ok(bytes)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, ControlError> {
        Self::short(self.0.read_u8())
    }

    pub(crate) fn u16(&mut self) -> Result<u16, ControlError> {
        Self::short(self.0.read_u16::<LittleEndian>())
    }

    pub(crate) fn u32(&mut self) -> Result<u32, ControlError> {
        Self::short(self.0.read_u32::<LittleEndian>())
    }

    pub(crate) fn i32(&mut self) -> Result<i32, ControlError> {
        Self::short(self.0.read_i32::<LittleEndian>())
    }

    /// Reads a byte that must be exactly 0 or 1.
    pub(crate) fn flag(&mut self) -> Result<bool, ControlError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ControlError::BadBody("boolean is not 0 or 1")),
        }
    }

    /// Reads a one-byte length prefix and that many UTF-8 bytes.
    pub(crate) fn string(&mut self, max: usize) -> Result<String, ControlError> {
        String::from_utf8(self.short_bytes(max)?).map_err(|_| ControlError::InvalidUtf8)
    }

    /// Reads a one-byte length prefix and that many raw bytes.
    pub(crate) fn short_bytes(&mut self, max: usize) -> Result<Vec<u8>, ControlError> {
        let len = usize::from(self.u8()?);

        // Check the declared length before allocating or reading.
        if len > max {
            return Err(ControlError::StringTooLong { max, actual: len });
        }

        let mut bytes = vec![0u8; len];
        Self::short(self.0.read_exact(&mut bytes))?;
        Ok(bytes)
    }

    /// Consumes and returns all remaining bytes.
    pub(crate) fn rest(&mut self) -> Result<Vec<u8>, ControlError> {
        let mut bytes = Vec::new();
        Self::short(self.0.read_to_end(&mut bytes))?;
        Ok(bytes)
    }

    /// Fails unless the whole body has been consumed.
    pub(crate) fn finish(&self) -> Result<(), ControlError> {
        let consumed = self.0.position();
        let total = self.0.get_ref().len() as u64;

        if consumed == total {
            Ok(())
        } else {
            Err(ControlError::BadBody("trailing bytes in body"))
        }
    }
}
