//! Mitsubishi PLC FX1N / FX3U hardware target profiles.

pub use fxladder_core::{FxSeries, FX1N_HARDWARE_NAME, FX3U_HARDWARE_NAME};

/// Fixed Pico-FX digital input pins `X0..X3` (Active Low, internal pull-up)
pub const FX3U_INPUT_PINS: [&str; 4] = ["GP10", "GP11", "GP12", "GP13"];
/// Fixed Pico-FX digital output pins `Y0..Y3`
pub const FX3U_OUTPUT_PINS: [&str; 4] = ["GP15", "GP14", "GP7", "GP6"];

/// Common Mitsubishi FX board digital I/O point presets (Input / Output counts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FxIoPreset {
    pub label: &'static str,
    pub inputs: usize,
    pub outputs: usize,
}

pub const FX_IO_PRESETS: [FxIoPreset; 7] = [
    FxIoPreset { label: "8 / 8 (Default)", inputs: 8, outputs: 8 },
    FxIoPreset { label: "FX-14MT (8 / 6)", inputs: 8, outputs: 6 },
    FxIoPreset { label: "FX-24MT (14 / 10)", inputs: 14, outputs: 10 },
    FxIoPreset { label: "FX-32MT (16 / 16)", inputs: 16, outputs: 16 },
    FxIoPreset { label: "FX-40MT (24 / 16)", inputs: 24, outputs: 16 },
    FxIoPreset { label: "FX-48MT (24 / 24)", inputs: 24, outputs: 24 },
    FxIoPreset { label: "FX-64MT (32 / 32)", inputs: 32, outputs: 32 },
];

/// PLC hardware target (Mitsubishi FX1N / FX3U series)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlcTarget {
    Fx1n,
    #[default]
    Fx3u,
}

impl PlcTarget {
    pub const ALL: [PlcTarget; 2] = [Self::Fx3u, Self::Fx1n];

    pub fn from_hardware(hardware: &str) -> Self {
        Self::from_series(FxSeries::from_hardware(hardware))
    }

    pub const fn to_series(self) -> FxSeries {
        match self {
            Self::Fx1n => FxSeries::Fx1n,
            Self::Fx3u => FxSeries::Fx3u,
        }
    }

    pub const fn from_series(series: FxSeries) -> Self {
        match series {
            FxSeries::Fx1n => Self::Fx1n,
            FxSeries::Fx3u => Self::Fx3u,
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::Fx3u => Self::Fx1n,
            Self::Fx1n => Self::Fx3u,
        }
    }

    pub const fn hardware_name(self) -> &'static str {
        match self {
            Self::Fx1n => FX1N_HARDWARE_NAME,
            Self::Fx3u => FX3U_HARDWARE_NAME,
        }
    }

    pub const fn mcu_name(self) -> &'static str {
        match self {
            Self::Fx1n => "FX1N",
            Self::Fx3u => "FX3U",
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Fx1n => "Mitsubishi FX1N",
            Self::Fx3u => "Mitsubishi FX3U",
        }
    }

    pub const fn default_baud(self) -> u32 {
        38_400
    }

    /// Default initial digital input table rows (`X0..X7`).
    pub const fn input_count(self) -> usize {
        8
    }

    /// Maximum addressable digital inputs for this series (`X0..X177` for FX1N, `X0..X377` for FX3U).
    pub const fn max_input_count(self) -> usize {
        match self {
            Self::Fx1n => 128,
            Self::Fx3u => 256,
        }
    }

    /// Default initial digital output table rows (`Y0..Y7`).
    pub const fn output_count(self) -> usize {
        8
    }

    /// Maximum addressable digital outputs for this series (`Y0..Y177` for FX1N, `Y0..Y377` for FX3U).
    pub const fn max_output_count(self) -> usize {
        match self {
            Self::Fx1n => 128,
            Self::Fx3u => 256,
        }
    }

    pub const fn max_program_bytes(self) -> usize {
        4000
    }

    pub const fn max_program_steps(self) -> usize {
        self.to_series().max_program_steps()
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
    fn fx3u_profile_and_fixed_pins() {
        let t = PlcTarget::from_hardware(FX3U_HARDWARE_NAME);
        assert_eq!(t, PlcTarget::Fx3u);
        assert_eq!(PlcTarget::default(), PlcTarget::Fx3u);
        assert_eq!(t.to_series(), FxSeries::Fx3u);
        assert_eq!(PlcTarget::from_series(FxSeries::Fx3u), PlcTarget::Fx3u);
        assert_eq!(t.hardware_name(), FX3U_HARDWARE_NAME);
        assert_eq!(t.mcu_name(), "FX3U");
        assert_eq!(t.display_label(), "Mitsubishi FX3U");
        assert_eq!(t.default_baud(), 38_400);
        assert_eq!(t.input_count(), 8);
        assert_eq!(t.output_count(), 8);
        assert_eq!(t.max_input_count(), 256);
        assert_eq!(t.max_output_count(), 256);
        assert_eq!(t.max_program_bytes(), 4000);
        assert_eq!(t.max_program_steps(), 64_000);
        assert_eq!(t.program_flash_location(), "FX Program 0x805C");
        assert_eq!(
            t.link_description(),
            "USB-CDC (/dev/ttyACM* / COMx), 38400 7E1"
        );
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

    #[test]
    fn fx1n_profile_and_legacy_hardware_normalization() {
        let fx1n = PlcTarget::from_hardware(FX1N_HARDWARE_NAME);
        assert_eq!(fx1n, PlcTarget::Fx1n);
        assert_eq!(fx1n.to_series(), FxSeries::Fx1n);
        assert_eq!(PlcTarget::from_series(FxSeries::Fx1n), PlcTarget::Fx1n);
        assert_eq!(fx1n.hardware_name(), FX1N_HARDWARE_NAME);
        assert_eq!(fx1n.mcu_name(), "FX1N");
        assert_eq!(fx1n.display_label(), "Mitsubishi FX1N");
        assert_eq!(fx1n.input_count(), 8);
        assert_eq!(fx1n.output_count(), 8);
        assert_eq!(fx1n.max_input_count(), 128);
        assert_eq!(fx1n.max_output_count(), 128);
        assert_eq!(fx1n.max_program_steps(), 8_000);
        assert_eq!(fx1n.toggle(), PlcTarget::Fx3u);
        assert_eq!(PlcTarget::Fx3u.toggle(), PlcTarget::Fx1n);

        // Legacy FX3U-40MT hardware header maps cleanly to Fx3u
        let legacy = PlcTarget::from_hardware("Mitsubishi PLC FX3U-40MT");
        assert_eq!(legacy, PlcTarget::Fx3u);
        assert_eq!(legacy.hardware_name(), FX3U_HARDWARE_NAME);
    }

    #[test]
    fn fx_io_presets_are_within_series_limits() {
        assert_eq!(FX_IO_PRESETS[0].inputs, 8);
        assert_eq!(FX_IO_PRESETS[0].outputs, 8);
        for preset in &FX_IO_PRESETS {
            assert!(!preset.label.is_empty());
            assert!(preset.inputs <= PlcTarget::Fx1n.max_input_count());
            assert!(preset.outputs <= PlcTarget::Fx1n.max_output_count());
            assert!(preset.inputs <= PlcTarget::Fx3u.max_input_count());
            assert!(preset.outputs <= PlcTarget::Fx3u.max_output_count());
        }
    }
}
