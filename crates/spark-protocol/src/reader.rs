//! Reads values from a payload. They're in the MessagePack format.

pub(crate) struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self(data)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn skip(&mut self, len: usize) -> Option<&'a [u8]> {
        let (skipped, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(skipped)
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.skip(1).map(|bytes| bytes[0])
    }

    pub fn bool(&mut self) -> Option<bool> {
        match self.byte()? {
            0xC2 => Some(false),
            0xC3 => Some(true),
            _ => None,
        }
    }

    pub fn u32(&mut self) -> Option<u32> {
        (self.byte()? == 0xCE).then_some(())?;
        self.skip(4)?.try_into().ok().map(u32::from_be_bytes)
    }

    pub fn float(&mut self) -> Option<f32> {
        (self.byte()? == 0xCA).then_some(())?;
        self.skip(4)?.try_into().ok().map(f32::from_be_bytes)
    }

    /// Reads the length of an array. Its items follow.
    pub fn array(&mut self) -> Option<u8> {
        let marker = self.byte()?;
        (marker & 0xF0 == 0x90).then_some(marker & 0x0F)
    }

    pub fn string(&mut self) -> Option<&'a [u8]> {
        let len = match self.byte()? {
            marker @ 0xA0..=0xBF => marker & 0x1F,
            0xD9 => self.byte()?,
            _ => return None,
        };
        self.skip(len.into())
    }

    /// Reads a string that has its length in front of it once more. That's how
    /// they are outside of tones.
    pub fn prefixed_string(&mut self) -> Option<&'a [u8]> {
        self.byte()?;
        self.string()
    }
}
