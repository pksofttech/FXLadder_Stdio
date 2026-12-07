pub mod cross_ref;
pub mod document;
pub mod fx_compiler;
pub mod fx_protocol;
pub mod gxw_import;
pub mod il_format;
pub use il_format as ld_format;
pub mod ladder;
pub mod plc_state;
pub mod report_export;
pub mod shape;
pub mod simulation;
pub mod special_regs;
pub mod svg_export;
pub mod validator;

pub use cross_ref::{
    build_cross_reference, AccessKind, CrossRefEntry, CrossRefReport, CrossRefUsage,
};
pub use document::Document;
pub use fx_compiler::{
    compile_ladder_to_fx, decompile_fx_to_ladder, FxCompiledProgram, FX_MAX_MPS_DEPTH,
};
pub use fx_protocol::{
    fx_force_bit_address, FxClient, FxDiagnostics, FxError, FxMemoryCapacity, FxParameterHeader,
    FxPlcIdentity, FxProgramBackup, FxRtcDateTime, FxStatus, FxTransferProgress, FxTransport,
    FxWriteReport, FX_MAX_CHUNK_BYTES, FX_MAX_PROGRAM_BYTES, FX_MIN_FLASH_WRITE_LEN,
    FX_PARAM_HEADER_LEN, FX_PARAM_START_ADDR, FX_PROGRAM_START_ADDR, FX_RTC_BYTE_LEN,
    FX_RTC_START_ADDR,
};
pub use gxw_import::{parse_gxw_bytes, parse_gxw_file, GxwImportReport};
pub use il_format::{IlParser, IlStepLine, LdParser};
pub use ladder::{
    parse_int_literal, CoilMode, CoilStyle, ContactMode, ContactStyle, FbParams, FxFuncCategory,
    FxFuncOp, FxFuncParams, FxSeries, GlobalSymbolTable, IOPortMapping, IecVarEntry,
    InsertPosition, LadderElement, LadderProgram, Rung, SchematicStyle, SymbolRecord, TypeTag,
    FX1N_HARDWARE_NAME, FX3U_HARDWARE_NAME,
};
pub use plc_state::{
    format_address, parse_direct_address, PlcSerialCommand, PlcStatusSnapshot,
};
pub use report_export::{escape_html, export_project_report_html, ProjectReportOptions};
pub use shape::{ColorRgb, Point2D, Shape, ShapeKind};
pub use simulation::{PlcSimulator, SimState};
pub use special_regs::{
    lookup_special_register, special_register_auto_tag, SpecialRegCategory, SpecialRegisterInfo,
    FX_SPECIAL_REGISTERS,
};
pub use svg_export::{export_program_to_svg, SvgExportOptions};
pub use validator::{
    branch_contains_any_coil, is_parallel_output_branch, is_structural_topology_rule,
    validate_program, ProgramValidationReport, ValidationIssue, ValidationPolicy,
    ValidationSeverity,
};
