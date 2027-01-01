//! One message on the connection to a TV: a length, and then a few fields as
//! protobuf writes them (`cast_channel.proto`).

use anyhow::{bail, ensure, Context};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// What the specification allows.
const LONGEST: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub from: String,
    pub to: String,
    pub space: String,
    pub body: Body,
}

/// Writes fields of protobuf.
#[derive(Default)]
pub struct Fields(pub Vec<u8>);

impl Fields {
    fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.0.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.0.push(value as u8);
    }

    pub fn number(&mut self, field: u32, value: u64) {
        self.varint(u64::from(field) << 3);
        self.varint(value);
    }

    pub fn bytes(&mut self, field: u32, value: &[u8]) {
        self.varint(u64::from(field) << 3 | 2);
        self.varint(value.len() as u64);
        self.0.extend_from_slice(value);
    }
}

pub enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// Reads all fields. What has another type is an error.
pub fn fields(mut rest: &[u8]) -> anyhow::Result<Vec<(u32, Value<'_>)>> {
    fn varint(rest: &mut &[u8]) -> anyhow::Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (first, more) = rest.split_first().context("the message ends early")?;
            *rest = more;
            value |= u64::from(first & 0x7f) << shift;
            if first & 0x80 == 0 {
                return Ok(value);
            }
        }
        bail!("a number is too long")
    }
    let mut all = Vec::new();
    while !rest.is_empty() {
        let tag = varint(&mut rest)?;
        let field = u32::try_from(tag >> 3)?;
        let value = match tag & 7 {
            0 => Value::Number(varint(&mut rest)?),
            2 => {
                let length = usize::try_from(varint(&mut rest)?)?;
                let (value, more) = rest
                    .split_at_checked(length)
                    .context("a field is cut off")?;
                rest = more;
                Value::Bytes(value)
            }
            other => bail!("a field has the type {other}"),
        };
        all.push((field, value));
    }
    Ok(all)
}

impl Message {
    fn write(&self) -> Vec<u8> {
        let mut out = Fields::default();
        out.number(1, 0);
        out.bytes(2, self.from.as_bytes());
        out.bytes(3, self.to.as_bytes());
        out.bytes(4, self.space.as_bytes());
        match &self.body {
            Body::Text(text) => {
                out.number(5, 0);
                out.bytes(6, text.as_bytes());
            }
            Body::Bytes(bytes) => {
                out.number(5, 1);
                out.bytes(7, bytes);
            }
        }
        out.0
    }

    fn read(bytes: &[u8]) -> anyhow::Result<Self> {
        let (mut from, mut to, mut space) = (None, None, None);
        let (mut text, mut binary, mut is_binary) = (None, None, false);
        let read = |bytes: &[u8]| String::from_utf8(bytes.to_vec());
        for (field, value) in fields(bytes)? {
            match (field, value) {
                (2, Value::Bytes(it)) => from = Some(read(it)?),
                (3, Value::Bytes(it)) => to = Some(read(it)?),
                (4, Value::Bytes(it)) => space = Some(read(it)?),
                (5, Value::Number(it)) => is_binary = it == 1,
                (6, Value::Bytes(it)) => text = Some(read(it)?),
                (7, Value::Bytes(it)) => binary = Some(it.to_vec()),
                _ => {}
            }
        }
        Ok(Self {
            from: from.context("nobody sent it")?,
            to: to.context("it is for nobody")?,
            space: space.context("it is about nothing")?,
            body: match is_binary {
                true => Body::Bytes(binary.unwrap_or_default()),
                false => Body::Text(text.unwrap_or_default()),
            },
        })
    }

    pub async fn send(&self, to: &mut (impl AsyncWrite + Unpin)) -> anyhow::Result<()> {
        let bytes = self.write();
        ensure!(bytes.len() <= LONGEST, "the message is too long");
        let mut all = (bytes.len() as u32).to_be_bytes().to_vec();
        all.extend(bytes);
        to.write_all(&all).await?;
        Ok(to.flush().await?)
    }

    /// Losing this in the middle loses the connection.
    pub async fn receive(from: &mut (impl AsyncRead + Unpin)) -> anyhow::Result<Self> {
        let length = from.read_u32().await? as usize;
        ensure!(length <= LONGEST, "the message is too long");
        let mut bytes = vec![0; length];
        from.read_exact(&mut bytes).await?;
        Self::read(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_message_comes_back() {
        for body in [Body::Text("{}".repeat(200)), Body::Bytes(vec![0, 255])] {
            let it = Message {
                from: "sender-0".into(),
                to: "receiver-0".into(),
                space: "urn:x-cast:com.google.cast.tp.connection".into(),
                body,
            };
            let mut bytes = Vec::new();
            it.send(&mut bytes).await.unwrap();
            assert_eq!(Message::receive(&mut &bytes[..]).await.unwrap(), it);
            for end in 0..bytes.len() {
                assert!(Message::receive(&mut &bytes[..end]).await.is_err());
                let _ = Message::read(&bytes[end..]);
            }
        }
        let long = [0, 1, 0, 1, 0];
        assert!(Message::receive(&mut &long[..]).await.is_err());
    }

    /// Made by hand from the specification of protobuf.
    #[test]
    fn it_is_what_others_write() {
        let it = Message {
            from: "a".into(),
            to: "b".into(),
            space: "c".into(),
            body: Body::Text("d".into()),
        };
        let bytes = [
            0x08, 0, 0x12, 1, b'a', 0x1a, 1, b'b', 0x22, 1, b'c', 0x28, 0, 0x32, 1, b'd',
        ];
        assert_eq!(it.write(), bytes);
    }
}
