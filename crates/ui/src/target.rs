//! Mitsubishi PLC FX3U-40MT hardware target profile.

/// Hardware target name for Mitsubishi PLC FX3U-40MT
pub const FX3U_40MT_TARGET_NAME: &str = "Mitsubishi PLC FX3U-40MT";

/// Fixed Pico-FX3U digital input pins `X0..X3` (Active Low, internal pull-up)
pub const FX3U_INPUT_PINS: [&str; 4] = ["GP10", "GP11", "GP12", "GP13"];
/// Fixed Pico-FX3U digital output pins `Y0..Y3`
pub const FX3U_OUTPUT_PINS: [&str; 4] = ["GP15", "GP14", "GP7", "GP6"];

/// PLC hardware target (pure Mitsubishi FX3U-40MT)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlcTarget {
    #[default]
    Fx3u40Mt,
}

impl PlcTarget {
    pub fn from_hardware(_hardware: &str) -> Self {
        Self::Fx3u40Mt
    }

    pub const fn mcu_name(self) -> &'static str {
        "FX3U-40MT"
    }

    pub const fn default_baud(self) -> u32 {
        38_400
    }

    pub const fn input_count(self) -> usize {
        24
    }

    pub const fn output_count(self) -> usize {
        16
    }

    pub const fn max_program_bytes(self) -> usize {
        4000
    }

    pub const fn program_flash_location(self) -> &'static str {
        "FX Program 0x805C"
    }

    pub const fn link_description(self) -> &'static str {
        "USB-CDC (/dev/ttyACM* / COMx), 38400 7E1"
    }

    pub fn fixed_input_pin(self, idx: usize) -> Option<&'static str> {
        FX3U_INPUT_PINS.get(idx).copied()
    }

    pub fn fixed_output_pin(self, idx: usize) -> Option<&'static str> {
        FX3U_OUTPUT_PINS.get(idx).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fx3u_40mt_profile_and_fixed_pins() {
        let t = PlcTarget::from_hardware(FX3U_40MT_TARGET_NAME);
        assert_eq!(t, PlcTarget::Fx3u40Mt);
        assert_eq!(t.mcu_name(), "FX3U-40MT");
        assert_eq!(t.default_baud(), 38_400);
        assert_eq!(t.input_count(), 24);
        assert_eq!(t.output_count(), 16);
        assert_eq!(t.max_program_bytes(), 4000);
        assert_eq!(t.program_flash_location(), "FX Program 0x805C");
        assert_eq!(t.link_description(), "USB-CDC (/dev/ttyACM* / COMx), 38400 7E1");
        assert_eq!(t.fixed_input_pin(0), Some("GP10"));
        assert_eq!(t.fixed_input_pin(1), Some("GP11"));
        assert_eq!(t.fixed_input_pin(2), Some("GP12"));
        assert_eq!(t.fixed_input_pin(3), Some("GP13"));
        assert_eq!(t.fixed_input_pin(4), None);
        assert_eq!(t.fixed_output_pin(0), Some("GP15"));
        assert_eq!(t.fixed_output_pin(1), Some("GP14"));
        assert_eq!(t.fixed_output_pin(2), Some("GP7"));
        assert_eq!(t.fixed_output_pin(3), Some("GP6"));
        assert_eq!(t.fixed_output_pin(4), None);
    }
}
