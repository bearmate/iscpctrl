use byteorder::{BigEndian, ByteOrder};
use std::{fmt, str::FromStr};

const EISCP_HEADER: [u8; 4] = [b'I', b'S', b'C', b'P'];
pub const EISCP_PORT: u16 = 60128;

#[derive(Debug)]
pub struct IscpOverEthernetPacket {
    eiscp_header: [u8; 4],
    header_size: u32,
    data_size: u32,
    version: u8,
    reserved: [u8; 3],
    start_char: u8,
    destination: u8,
    pub data: IscpMsg,
}

impl IscpOverEthernetPacket {
    pub fn new(cmd: &str, parameter: String) -> Self {
        let data = IscpMsg::new(cmd, parameter);
        data.into()
    }

    pub fn validate(&self) -> bool {
        self.eiscp_header == EISCP_HEADER
            && self.header_size == 16
            && self.data_size == self.data.len() as u32 + 2
            && self.start_char == b'!'
    }

    pub fn decode(buf: &mut &[u8]) -> Self {
        let mut eiscp_header = [0u8; 4];
        eiscp_header.clone_from_slice(buf.take_front(4));
        let header_size = BigEndian::read_u32(buf.take_front(4));
        let data_size = BigEndian::read_u32(buf.take_front(4));
        let version = *buf.take_front1();
        let mut reserved = [0u8; 3];
        reserved.clone_from_slice(buf.take_front(3));
        let start_char = *buf.take_front1();
        let destination = *buf.take_front1();
        let data = IscpMsg::decode(&mut &buf[0..(data_size as usize - 2)]);

        IscpOverEthernetPacket {
            eiscp_header,
            header_size,
            data_size,
            version,
            reserved,
            start_char,
            destination,
            data,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut buffer = Vec::new();

        for byte in self.eiscp_header {
            buffer.push(byte);
        }
        for byte in self.header_size.to_be_bytes() {
            buffer.push(byte);
        }
        for byte in self.data_size.to_be_bytes() {
            buffer.push(byte);
        }
        buffer.push(self.version);
        for byte in self.reserved {
            buffer.push(byte);
        }
        buffer.push(self.start_char);
        buffer.push(self.destination);
        buffer.push(self.data.command.0);
        buffer.push(self.data.command.1);
        buffer.push(self.data.command.2);
        for &byte in &self.data.parameter {
            buffer.push(byte);
        }

        buffer
    }
}

impl From<IscpMsg> for IscpOverEthernetPacket {
    fn from(data: IscpMsg) -> Self {
        IscpOverEthernetPacket {
            eiscp_header: EISCP_HEADER,
            header_size: 16,
            data_size: data.len() as u32 + 2,
            version: 1,
            reserved: [0; 3],
            start_char: b'!',
            destination: b'1',
            data,
        }
    }
}

impl fmt::Display for IscpOverEthernetPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}{}{} v{}: {}{} {}",
            char::from(self.eiscp_header[0]),
            char::from(self.eiscp_header[1]),
            char::from(self.eiscp_header[2]),
            char::from(self.eiscp_header[3]),
            self.version,
            char::from(self.start_char),
            char::from(self.destination),
            self.data
        )
    }
}

#[derive(Debug, Clone)]
pub struct IscpMsg {
    pub command: IscpCmd,
    pub parameter: Vec<u8>,
}

impl IscpMsg {
    pub fn new(cmd: &str, mut parameter: String) -> Self {
        parameter.push('\n');

        IscpMsg {
            command: IscpCmd::new(cmd),
            parameter: parameter.into_bytes(),
        }
    }

    pub fn len(&self) -> usize {
        self.parameter.len() + 3
    }

    pub fn decode(buf: &mut &[u8]) -> Self {
        let command = IscpCmd::decode(buf);
        let parameter = buf.iter().copied().collect();

        IscpMsg { command, parameter }
    }
}

impl fmt::Display for IscpMsg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let is_end_character = |c| c == b'\r' || c == b'\n' || c == 0x1a;
        let mut parameter = &*self.parameter;
        while let Some(c) = parameter.last() {
            if !is_end_character(*c) {
                break;
            }
            parameter = &parameter[..parameter.len() - 1];
        }
        let s = String::from_utf8_lossy(parameter);
        write!(f, "{}({})", self.command, s)
    }
}

impl FromStr for IscpMsg {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut chars = s.chars();

        let cmd = [
            chars.next().unwrap_or(' '),
            chars.next().unwrap_or(' '),
            chars.next().unwrap_or(' '),
        ];

        for ch in &cmd {
            if !ch.is_ascii_uppercase() {
                return Err("Invalid ISCP Command");
            }
        }

        let command = IscpCmd(cmd[0] as u8, cmd[1] as u8, cmd[2] as u8);
        let parameter: String = chars.skip_while(|ch| ch.is_whitespace()).collect();
        let mut parameter = parameter.into_bytes();
        parameter.push(b'\n');

        Ok(IscpMsg { command, parameter })
    }
}

#[derive(Debug, Clone)]
pub struct IscpCmd(u8, u8, u8);

impl IscpCmd {
    pub fn new(cmd: &str) -> IscpCmd {
        // TODO: error handling
        let mut bytes = cmd.bytes();
        IscpCmd(
            bytes.next().unwrap(),
            bytes.next().unwrap(),
            bytes.next().unwrap(),
        )
    }

    pub fn decode(buf: &mut &[u8]) -> Self {
        IscpCmd(*buf.take_front1(), *buf.take_front1(), *buf.take_front1())
    }
}

impl fmt::Display for IscpCmd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}{}",
            char::from(self.0),
            char::from(self.1),
            char::from(self.2)
        )
    }
}

trait SliceTake {
    type Item;

    fn take_front(&mut self, size: usize) -> &[Self::Item];
    fn take_front1(&mut self) -> &Self::Item {
        &self.take_front(1)[0]
    }
}

impl<'a, T> SliceTake for &'a [T] {
    type Item = T;

    fn take_front(&mut self, size: usize) -> &[Self::Item] {
        let (prefix, other) = self.split_at(size);
        *self = other;
        prefix
    }
}
