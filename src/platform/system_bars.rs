//! System status/navigation bar style contract (`UIStatusBarStyle` / `WindowInsetsControllerCompat`) (#865).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemBarStyle {
    #[default]
    Auto,
    LightContent,
    DarkContent,
    Hidden,
}

pub trait SystemBarsBackend {
    fn set_style(&self, style: SystemBarStyle) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSystemBarsBackend;

impl SystemBarsBackend for NoopSystemBarsBackend {
    fn set_style(&self, _style: SystemBarStyle) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_system_bars_with(
    style: SystemBarStyle,
    backend: &dyn SystemBarsBackend,
) -> Result<(), String> {
    backend.set_style(style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Rec(Cell<SystemBarStyle>);
    impl SystemBarsBackend for Rec {
        fn set_style(&self, s: SystemBarStyle) -> Result<(), String> {
            self.0.set(s);
            Ok(())
        }
    }
    #[test]
    fn updates_system_bar_style() {
        let b = Rec(Cell::new(SystemBarStyle::Auto));
        set_system_bars_with(SystemBarStyle::DarkContent, &b).unwrap();
        assert_eq!(b.0.get(), SystemBarStyle::DarkContent);
    }
}
