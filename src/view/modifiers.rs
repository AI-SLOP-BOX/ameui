use super::*;

impl EdgeInsets {
    pub const fn all(value: u32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    pub const fn vertical_horizontal(vertical: u32, horizontal: u32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }
}

#[path = "modifiers/part01.rs"]
mod part01;
#[path = "modifiers/part02.rs"]
mod part02;
