//! Colors.

/// What a character is, and so its color.
pub const PLAIN: u8 = 0;
pub const KEYWORD: u8 = 1;
pub const TYPE: u8 = 2;
pub const FUNCTION: u8 = 3;
pub const STRING: u8 = 4;
pub const NUMBER: u8 = 5;
pub const COMMENT: u8 = 6;
pub const PUNCTUATION: u8 = 7;
pub const ATTRIBUTE: u8 = 8;
pub const GUTTER: u8 = 9;
pub const TITLE: u8 = 10;
pub const CLASSES: usize = 11;

pub struct Theme {
    pub name: &'static str,
    /// The gradient's stops, from the top left to the bottom right.
    pub from: u32,
    pub middle: u32,
    pub to: u32,
    pub window: u32,
    pub ink: [u32; CLASSES],
}

pub const THEMES: [Theme; 6] = [
    Theme {
        name: "candy",
        from: 0xff5f8f, middle: 0xa65bf0, to: 0x4f7bff, window: 0x16141f,
        ink: [0xe8e6f2, 0xff7ab8, 0x7fdbff, 0xffd580, 0xa8e6a1, 0xffab70, 0x77738c, 0xa9a5bf, 0xc3a6ff, 0x4d4a5e, 0x8f8ba6],
    },
    Theme {
        name: "ember",
        from: 0xffb347, middle: 0xff6a3d, to: 0xc2255c, window: 0x1c1512,
        ink: [0xf3e9e2, 0xff8c5a, 0xffd08a, 0xffe3a8, 0xb9d98a, 0xf59fbc, 0x8a776c, 0xbfaea3, 0xe8a87c, 0x5a4a41, 0xa08d82],
    },
    Theme {
        name: "ocean",
        from: 0x34e7c5, middle: 0x2a9df4, to: 0x3b3fd8, window: 0x0e1726,
        ink: [0xdde7f5, 0x7cc4ff, 0x5eead4, 0xc4b5fd, 0xa7f3a0, 0xfdba74, 0x64789a, 0x94a7c4, 0xf0abfc, 0x3a4a66, 0x7f93b3],
    },
    Theme {
        name: "forest",
        from: 0xd9f99d, middle: 0x4ade80, to: 0x0f766e, window: 0x101a15,
        ink: [0xe2efe6, 0x86efac, 0x7dd3fc, 0xfde68a, 0xfcd9a5, 0xf9a8d4, 0x64806f, 0x9bb5a5, 0xc4b5fd, 0x3b5145, 0x86a092],
    },
    Theme {
        name: "mono",
        from: 0xe4e4e7, middle: 0xa1a1aa, to: 0x52525b, window: 0x18181b,
        ink: [0xe4e4e7, 0xffffff, 0xd4d4d8, 0xfafafa, 0xa1a1aa, 0xd4d4d8, 0x71717a, 0xa1a1aa, 0xd4d4d8, 0x52525b, 0x8f8f99],
    },
    Theme {
        name: "paper",
        from: 0xfde2e4, middle: 0xe2d5fb, to: 0xc6e2ff, window: 0xffffff,
        ink: [0x24292f, 0xcf222e, 0x0550ae, 0x8250df, 0x116329, 0x953800, 0x7a828b, 0x57606a, 0x9a6700, 0xc4cad1, 0x7a828b],
    },
];
