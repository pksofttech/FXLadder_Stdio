//! Pure Rust Mitsubishi GX Works2 (`.gxw`) project importer.
//!
//! Parses OLE2 Compound File Binary Format (CFBF) containers with zero external dependencies,
//! extracts the nested `_hdb` project database, decodes GX Works2 `.pou` / `.res` instruction
//! token streams into Mitsubishi FX3U/FX1N Instruction List (IL), and feeds them through
//! [`crate::IlParser::parse`] to produce a native [`LadderProgram`].

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::il_format::IlParser;
use crate::ladder::{
    LadderElement, LadderProgram, TypeTag, FX1N_HARDWARE_NAME, FX3U_HARDWARE_NAME,
};

const CFBF_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const CFBF_ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const CFBF_FREESECT: u32 = 0xFFFF_FFFF;

/// Summary report returned when importing a GX Works2 `.gxw` project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GxwImportReport {
    pub project_name: String,
    pub hardware: String,
    pub rung_count: usize,
    pub warnings: Vec<String>,
}

/// Parse a Mitsubishi GX Works2 `.gxw` project file from disk.
pub fn parse_gxw_file(path: &Path) -> Result<(LadderProgram, GxwImportReport), String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read GXW file '{}': {}", path.display(), e))?;
    parse_gxw_bytes(&bytes)
}

/// Parse a Mitsubishi GX Works2 `.gxw` project from raw bytes.
pub fn parse_gxw_bytes(data: &[u8]) -> Result<(LadderProgram, GxwImportReport), String> {
    let outer_streams = parse_cfbf(data)?;

    let project_name = find_stream_ci(&outer_streams, "projectlist.xml")
        .and_then(|bytes| extract_project_name(&decode_xml_text(bytes)))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "GX Works2 Project".to_string());

    let id_to_name = find_stream_ci(&outer_streams, "projectdatalist.xml")
        .map(|bytes| parse_project_data_list(&decode_xml_text(bytes)))
        .unwrap_or_default();

    let hdb_bytes = find_stream_ci(&outer_streams, "_hdb")
        .ok_or_else(|| "GXW container is missing inner '_hdb' database stream".to_string())?;
    let inner_raw = parse_cfbf(hdb_bytes)
        .map_err(|e| format!("Failed to parse inner '_hdb' CFBF stream: {}", e))?;

    // Map numeric stream IDs in `_hdb` to their logical filenames from `projectdatalist.xml`.
    let mut named_streams: HashMap<String, Vec<u8>> = HashMap::new();
    for (raw_name, bytes) in inner_raw {
        if let Some(logical_name) = id_to_name.get(&raw_name) {
            named_streams.insert(logical_name.clone(), bytes);
        } else {
            named_streams.insert(raw_name, bytes);
        }
    }

    let hardware = detect_hardware(&named_streams);

    let (prog_stream_name, prog_bytes) = select_program_stream(&named_streams).ok_or_else(|| {
        "No GX Works2 program body stream ('MAIN.Program.pou' or 'MAIN.res') found in project"
            .to_string()
    })?;

    let is_res = prog_stream_name.to_ascii_lowercase().ends_with(".res");
    let tokens = extract_pou_tokens(prog_bytes, is_res)?;
    let (il_text, warnings) = decode_tokens_to_il(&tokens)?;

    let mut prog = IlParser::parse(&il_text)
        .map_err(|e| format!("Failed to parse decoded GXW IL into LadderProgram: {}", e))?;

    prog.hardware = hardware.clone();
    prog.title = format!("{} (GX Works2 .gxw)", project_name);

    // Optional device comments from COMMENT.qcd (best-effort; never fails import)
    if let Some(qcd_bytes) = find_comment_stream(&named_streams) {
        let comments = parse_comment_qcd(qcd_bytes);
        apply_device_comments(&mut prog, &comments);
    }

    prog.sync_symbols_from_elements_and_io();

    let report = GxwImportReport {
        project_name,
        hardware,
        rung_count: prog.rungs.len(),
        warnings,
    };
    Ok((prog, report))
}

// ============================================================================
// Pure Rust CFBF (OLE2 Compound File Binary Format) Reader
// ============================================================================

#[inline]
fn read_u16_le(data: &[u8], off: usize) -> Result<u16, String> {
    let slice = data
        .get(off..off + 2)
        .ok_or_else(|| format!("Unexpected EOF reading u16 at offset 0x{:X}", off))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
fn read_u32_le(data: &[u8], off: usize) -> Result<u32, String> {
    let slice = data
        .get(off..off + 4)
        .ok_or_else(|| format!("Unexpected EOF reading u32 at offset 0x{:X}", off))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
fn read_u64_le(data: &[u8], off: usize) -> Result<u64, String> {
    let slice = data
        .get(off..off + 8)
        .ok_or_else(|| format!("Unexpected EOF reading u64 at offset 0x{:X}", off))?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn read_sector(data: &[u8], sector_size: usize, sec_idx: u32) -> Result<&[u8], String> {
    let offset = (sec_idx as usize)
        .checked_add(1)
        .and_then(|s| s.checked_mul(sector_size))
        .ok_or_else(|| format!("CFBF sector index overflow: {}", sec_idx))?;
    let end = offset
        .checked_add(sector_size)
        .ok_or_else(|| format!("CFBF sector end overflow: {}", sec_idx))?;
    data.get(offset..end).ok_or_else(|| {
        format!(
            "CFBF sector {} out of bounds (offset {}, file size {})",
            sec_idx,
            offset,
            data.len()
        )
    })
}

fn read_fat_chain(
    data: &[u8],
    sector_size: usize,
    fat: &[u32],
    start_sec: u32,
    size_limit: Option<usize>,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut cur = start_sec;
    let mut seen = HashSet::new();

    while cur < CFBF_ENDOFCHAIN {
        if !seen.insert(cur) {
            return Err(format!("CFBF FAT chain cycle detected at sector {}", cur));
        }
        let sec = read_sector(data, sector_size, cur)?;
        out.extend_from_slice(sec);
        if let Some(limit) = size_limit {
            if out.len() >= limit {
                out.truncate(limit);
                return Ok(out);
            }
        }
        let next = *fat.get(cur as usize).ok_or_else(|| {
            format!(
                "CFBF FAT index {} out of bounds (FAT entries: {})",
                cur,
                fat.len()
            )
        })?;
        cur = next;
    }

    if let Some(limit) = size_limit {
        out.truncate(limit);
    }
    Ok(out)
}

fn read_minifat_chain(
    ministream: &[u8],
    mini_size: usize,
    minifat: &[u32],
    start_sec: u32,
    stream_size: usize,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(stream_size.min(ministream.len()));
    let mut cur = start_sec;
    let mut seen = HashSet::new();

    while cur < CFBF_ENDOFCHAIN && out.len() < stream_size {
        if !seen.insert(cur) {
            return Err(format!(
                "CFBF MiniFAT chain cycle detected at mini-sector {}",
                cur
            ));
        }
        let off = (cur as usize)
            .checked_mul(mini_size)
            .ok_or_else(|| format!("CFBF mini-sector offset overflow: {}", cur))?;
        let end = off
            .checked_add(mini_size)
            .ok_or_else(|| format!("CFBF mini-sector end overflow: {}", cur))?;
        let chunk = ministream.get(off..end).ok_or_else(|| {
            format!(
                "CFBF mini-sector {} out of bounds (ministream size {})",
                cur,
                ministream.len()
            )
        })?;
        out.extend_from_slice(chunk);
        if out.len() >= stream_size {
            break;
        }
        let next = *minifat.get(cur as usize).ok_or_else(|| {
            format!(
                "CFBF MiniFAT index {} out of bounds (MiniFAT entries: {})",
                cur,
                minifat.len()
            )
        })?;
        cur = next;
    }

    out.truncate(stream_size);
    Ok(out)
}

fn decode_utf16le_lossy(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    String::from_utf16_lossy(&units)
}

fn parse_cfbf(data: &[u8]) -> Result<HashMap<String, Vec<u8>>, String> {
    if data.len() < 512 {
        return Err(format!(
            "Not a valid CFBF/OLE2 file (too short: {} bytes)",
            data.len()
        ));
    }
    if data[..8] != CFBF_MAGIC {
        return Err("Not a valid CFBF/OLE2 file (invalid magic signature)".to_string());
    }

    let sector_shift = read_u16_le(data, 30)?;
    let mini_shift = read_u16_le(data, 32)?;
    if !(9..=16).contains(&sector_shift) {
        return Err(format!("Invalid CFBF sector shift: {}", sector_shift));
    }
    if mini_shift < 3 || mini_shift > sector_shift {
        return Err(format!("Invalid CFBF mini-sector shift: {}", mini_shift));
    }

    let sector_size: usize = 1usize << sector_shift;
    let mini_size: usize = 1usize << mini_shift;
    let fat_sec_count = read_u32_le(data, 44)? as usize;
    let first_dir_sec = read_u32_le(data, 48)?;
    let mini_cutoff = read_u32_le(data, 56)? as usize;
    let first_minifat_sec = read_u32_le(data, 60)?;
    let first_difat_sec = read_u32_le(data, 68)?;
    let difat_sec_count = read_u32_le(data, 72)? as usize;

    // 1. Collect DIFAT entries (109 inline + DIFAT sector chain)
    let max_sectors = data.len() / sector_size;
    let mut difat = Vec::with_capacity(109);
    for i in 0..109 {
        difat.push(read_u32_le(data, 76 + i * 4)?);
    }

    let mut cur_difat = first_difat_sec;
    let mut seen_difat = HashSet::new();
    let entries_per_difat = (sector_size / 4).saturating_sub(1);
    for _ in 0..difat_sec_count.min(max_sectors) {
        if cur_difat >= CFBF_ENDOFCHAIN {
            break;
        }
        if !seen_difat.insert(cur_difat) {
            return Err(format!(
                "CFBF DIFAT chain cycle detected at sector {}",
                cur_difat
            ));
        }
        let sec = read_sector(data, sector_size, cur_difat)?;
        for i in 0..entries_per_difat {
            difat.push(read_u32_le(sec, i * 4)?);
        }
        cur_difat = read_u32_le(sec, sector_size - 4)?;
    }

    // 2. Build FAT
    let entries_per_sec = sector_size / 4;
    let mut fat =
        Vec::with_capacity(fat_sec_count.min(difat.len()).min(max_sectors) * entries_per_sec);
    for &sec_idx in difat.iter().take(fat_sec_count) {
        if sec_idx >= CFBF_ENDOFCHAIN || sec_idx == CFBF_FREESECT {
            break;
        }
        let sec = read_sector(data, sector_size, sec_idx)?;
        for i in 0..entries_per_sec {
            fat.push(read_u32_le(sec, i * 4)?);
        }
    }

    // 3. Build MiniFAT
    let minifat = if first_minifat_sec < CFBF_ENDOFCHAIN {
        let minifat_bytes = read_fat_chain(data, sector_size, &fat, first_minifat_sec, None)?;
        let mut mf = Vec::with_capacity(minifat_bytes.len() / 4);
        for chunk in minifat_bytes.chunks_exact(4) {
            mf.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        mf
    } else {
        Vec::new()
    };

    // 4. Read Directory Entries
    let dir_bytes = read_fat_chain(data, sector_size, &fat, first_dir_sec, None)?;

    struct DirEntry {
        name: String,
        etype: u8,
        start_sec: u32,
        size: usize,
    }

    let mut entries = Vec::new();
    for entry in dir_bytes.chunks_exact(128) {
        let etype = entry[66];
        if etype == 0 {
            continue;
        }
        let raw_name_len = (read_u16_le(entry, 64)? as usize).min(64);
        let name_bytes_len = raw_name_len.saturating_sub(2);
        let name = decode_utf16le_lossy(&entry[..name_bytes_len])
            .trim_end_matches('\0')
            .to_string();
        let start_sec = read_u32_le(entry, 116)?;
        let size = if sector_size == 512 {
            read_u32_le(entry, 120)? as usize
        } else {
            let sz64 = read_u64_le(entry, 120)?;
            usize::try_from(sz64)
                .map_err(|_| format!("CFBF stream size overflow: {}", sz64))?
        };
        entries.push(DirEntry {
            name,
            etype,
            start_sec,
            size,
        });
    }

    // 5. Extract Root Entry MiniStream (etype == 5)
    let ministream = if let Some(root) = entries.iter().find(|e| e.etype == 5) {
        if root.size > 0 && root.start_sec < CFBF_ENDOFCHAIN {
            read_fat_chain(data, sector_size, &fat, root.start_sec, Some(root.size))?
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    // 6. Extract all Stream entries (etype == 2)
    let mut streams = HashMap::new();
    for entry in entries.into_iter().filter(|e| e.etype == 2) {
        let bytes = if entry.size == 0 || entry.start_sec >= CFBF_ENDOFCHAIN {
            Vec::new()
        } else if entry.size < mini_cutoff {
            read_minifat_chain(&ministream, mini_size, &minifat, entry.start_sec, entry.size)?
        } else {
            read_fat_chain(data, sector_size, &fat, entry.start_sec, Some(entry.size))?
        };
        streams.insert(entry.name, bytes);
    }

    Ok(streams)
}

// ============================================================================
// XML & Project Metadata Helpers
// ============================================================================

fn find_stream_ci<'a>(streams: &'a HashMap<String, Vec<u8>>, name: &str) -> Option<&'a [u8]> {
    if let Some(v) = streams.get(name) {
        return Some(v.as_slice());
    }
    streams
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_slice())
}

fn decode_xml_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        decode_utf16le_lossy(&bytes[2..])
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else if bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0 {
        decode_utf16le_lossy(bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn extract_xml_tag_value<'a>(text: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = text.find(&open)? + open.len();
    let rest = &text[start..];
    let end = rest.find(&close)?;
    Some((rest[..end].trim(), &rest[end + close.len()..]))
}

fn extract_project_name(xml: &str) -> Option<String> {
    let search_slice = if let Some(idx) = xml.find("<D_Project") {
        &xml[idx..]
    } else {
        xml
    };
    extract_xml_tag_value(search_slice, "szName").map(|(val, _)| val.to_string())
}

fn parse_project_data_list(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut rest = xml;
    while let Some((id_val, after_id)) = extract_xml_tag_value(rest, "iID") {
        if let Some((name_val, after_name)) = extract_xml_tag_value(after_id, "szName") {
            if !id_val.is_empty() && !name_val.is_empty() {
                map.insert(id_val.to_string(), name_val.to_string());
            }
            rest = after_name;
        } else {
            break;
        }
    }
    map
}

fn detect_hardware(named_streams: &HashMap<String, Vec<u8>>) -> String {
    for (name, bytes) in named_streams {
        if name.to_ascii_lowercase().ends_with(".prj") {
            let utf16 = decode_utf16le_lossy(bytes).to_ascii_uppercase();
            let ascii = String::from_utf8_lossy(bytes).to_ascii_uppercase();
            if utf16.contains("FX1N")
                || utf16.contains("FX1S")
                || ascii.contains("FX1N")
                || ascii.contains("FX1S")
            {
                return FX1N_HARDWARE_NAME.to_string();
            }
        }
    }
    FX3U_HARDWARE_NAME.to_string()
}

fn select_program_stream<'a>(
    named_streams: &'a HashMap<String, Vec<u8>>,
) -> Option<(&'a str, &'a [u8])> {
    // 1. Prefer MAIN.Program.pou
    for (name, bytes) in named_streams {
        if name.eq_ignore_ascii_case("MAIN.Program.pou") && !bytes.is_empty() {
            return Some((name.as_str(), bytes.as_slice()));
        }
    }
    // 2. Any *.Program.pou (deterministic order)
    let mut pous: Vec<(&str, &[u8])> = named_streams
        .iter()
        .filter(|(k, v)| k.to_ascii_lowercase().ends_with(".program.pou") && !v.is_empty())
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    pous.sort_by_key(|(k, _)| k.to_ascii_lowercase());
    if let Some(first) = pous.first().copied() {
        return Some(first);
    }
    // 3. Fallback to MAIN.res
    for (name, bytes) in named_streams {
        if name.eq_ignore_ascii_case("MAIN.res") && !bytes.is_empty() {
            return Some((name.as_str(), bytes.as_slice()));
        }
    }
    // 4. Any *.res
    let mut ress: Vec<(&str, &[u8])> = named_streams
        .iter()
        .filter(|(k, v)| k.to_ascii_lowercase().ends_with(".res") && !v.is_empty())
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    ress.sort_by_key(|(k, _)| k.to_ascii_lowercase());
    ress.first().copied()
}

fn find_comment_stream<'a>(named_streams: &'a HashMap<String, Vec<u8>>) -> Option<&'a [u8]> {
    if let Some(v) = find_stream_ci(named_streams, "COMMENT.qcd") {
        return Some(v);
    }
    named_streams
        .iter()
        .find(|(k, v)| k.to_ascii_lowercase().ends_with(".qcd") && !v.is_empty())
        .map(|(_, v)| v.as_slice())
}

// ============================================================================
// GX Works2 .pou / .res Token Stream Extraction & Decoder
// ============================================================================

/// Validate that a plausible framed token stream starts at `pos` (`[len, payload..., len]`).
fn is_valid_token_stream_start(data: &[u8], pos: usize) -> bool {
    if pos >= data.len() {
        return false;
    }
    let len0 = data[pos] as usize;
    if len0 < 3 || pos + len0 > data.len() || data[pos + len0 - 1] as usize != len0 {
        return false;
    }
    // Either single END token (03 34 03) or at least two valid framed tokens in a row.
    if len0 == 3 && data[pos + 1] == 0x34 {
        return true;
    }
    let next_pos = pos + len0;
    if next_pos >= data.len() {
        return false;
    }
    let len1 = data[next_pos] as usize;
    len1 >= 3 && next_pos + len1 <= data.len() && data[next_pos + len1 - 1] as usize == len1
}

fn find_token_stream_start(data: &[u8], is_res: bool) -> Result<usize, String> {
    let search_limit = data.len().min(128);

    // 1. Search header for FF FF FF FF marker immediately preceding the framed token stream
    if search_limit >= 4 {
        for i in 0..=search_limit - 4 {
            if data[i..i + 4] == [0xFF, 0xFF, 0xFF, 0xFF] {
                let candidate = i + 4;
                if is_valid_token_stream_start(data, candidate) {
                    return Ok(candidate);
                }
            }
        }
    }

    // 2. Fallback for MAIN.res (offset 0x3A) or standard .pou offset (0x4F)
    let fallback_offsets: &[usize] = if is_res {
        &[0x3A, 0x4F]
    } else {
        &[0x4F, 0x3A]
    };
    for &off in fallback_offsets {
        if is_valid_token_stream_start(data, off) {
            return Ok(off);
        }
    }

    // 3. Last resort: scan header for an LD/LDI/LDP/LDF/END framed start
    for i in 0..search_limit {
        if is_valid_token_stream_start(data, i) {
            let b1 = data[i + 1];
            if matches!(b1, 0x00 | 0x01 | 0x02 | 0x34) {
                return Ok(i);
            }
        }
    }

    Err("Unable to locate GX Works2 instruction token stream header".to_string())
}

fn extract_pou_tokens(data: &[u8], is_res: bool) -> Result<Vec<&[u8]>, String> {
    let mut pos = find_token_stream_start(data, is_res)?;
    let mut tokens = Vec::new();

    while pos < data.len() {
        let len = data[pos] as usize;
        if len == 0 {
            break;
        }
        if len < 3 || pos + len > data.len() || data[pos + len - 1] as usize != len {
            break;
        }
        let payload = &data[pos + 1..pos + len - 1];
        tokens.push(payload);
        pos += len;
        if payload == [0x34] {
            break;
        }
    }

    if tokens.is_empty() {
        return Err("GX Works2 token stream contained no instructions".to_string());
    }
    Ok(tokens)
}

fn decode_u32_var(val: &[u8]) -> Result<u32, String> {
    match val.len() {
        1 => Ok(val[0] as u32),
        2 => Ok(u16::from_le_bytes([val[0], val[1]]) as u32),
        4 => Ok(u32::from_le_bytes([val[0], val[1], val[2], val[3]])),
        _ => Err(format!(
            "Unsupported GXW unsigned operand byte length: {}",
            val.len()
        )),
    }
}

fn decode_k_signed(val: &[u8]) -> Result<i32, String> {
    match val.len() {
        1 => Ok(val[0] as i32),
        2 => Ok(i16::from_le_bytes([val[0], val[1]]) as i32),
        4 => Ok(i32::from_le_bytes([val[0], val[1], val[2], val[3]])),
        _ => Err(format!(
            "Unsupported GXW K-constant byte length: {}",
            val.len()
        )),
    }
}

/// Decode a single GX Works2 operand token payload into Mitsubishi FX address/constant notation.
fn decode_gxw_operand(payload: &[u8]) -> Result<String, String> {
    if payload.len() < 2 {
        return Err(format!("GXW operand payload too short: {:02X?}", payload));
    }
    let tag = payload[0];
    let val = &payload[1..];
    match tag {
        0x9C => Ok(format!("X{:o}", decode_u32_var(val)?)),
        0x9D => Ok(format!("Y{:o}", decode_u32_var(val)?)),
        0x90 => Ok(format!("M{}", decode_u32_var(val)?)),
        0x98 => Ok(format!("S{}", decode_u32_var(val)?)),
        0xA8 => Ok(format!("D{}", decode_u32_var(val)?)),
        0xC2 => Ok(format!("T{}", decode_u32_var(val)?)),
        0xC5 => Ok(format!("C{}", decode_u32_var(val)?)),
        0xE8 => Ok(format!("K{}", decode_k_signed(val)?)),
        0xEA => Ok(format!("H{:X}", decode_u32_var(val)?)),
        0xCC | 0xF4 => Ok(format!("P{}", decode_u32_var(val)?)),
        other => Err(format!(
            "Unknown GXW operand device tag 0x{:02X} (payload: {:02X?})",
            other, payload
        )),
    }
}

fn lookup_applied_mnemonic(group: u8, sub: u8, code: u8) -> Option<&'static str> {
    match (group, sub, code) {
        (0x48, 0x07, 0x06) => Some("CMP"),
        (0x48, 0x09, 0x08) => Some("ZCP"),
        (0x49, 0x07, 0x28) => Some("ADD"),
        (0x49, 0x07, 0x2A) => Some("SUB"),
        (0x49, 0x07, 0x2C) => Some("MUL"),
        (0x49, 0x07, 0x2E) => Some("DIV"),
        (0x4A, 0x03, 0x00) => Some("INC"),
        (0x4A, 0x03, 0x02) => Some("DEC"),
        (0x4B, 0x07, 0x00) => Some("WAND"),
        (0x4B, 0x07, 0x02) => Some("WOR"),
        (0x4B, 0x07, 0x04) => Some("WXOR"),
        (0x4C, 0x05, 0x00) => Some("MOV"),
        (0x4C, 0x05, 0x01) => Some("DMOV"),
        (0x4C, 0x07, 0x06) => Some("BMOV"),
        (0x4C, 0x07, 0x08) => Some("FMOV"),
        (0x4C, 0x05, 0x0A) => Some("XCH"),
        (0x4C, 0x05, 0x0C) => Some("BCD"),
        (0x4C, 0x05, 0x0E) => Some("BIN"),
        (0x5F, 0x09, 0x20) => Some("FROM"),
        (0x5F, 0x09, 0x22) => Some("TO"),
        (0x5F, 0x09, 0x24) => Some("RS"),
        _ => None,
    }
}

fn next_operand<'a>(tokens: &[&'a [u8]], idx: &mut usize, instr: &str) -> Result<String, String> {
    let tok = tokens
        .get(*idx)
        .ok_or_else(|| format!("Unexpected end of GXW token stream reading operand for {}", instr))?;
    *idx += 1;
    decode_gxw_operand(tok)
}

fn decode_tokens_to_il(tokens: &[&[u8]]) -> Result<(String, Vec<String>), String> {
    let mut lines: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut idx = 0;

    while idx < tokens.len() {
        let tok = tokens[idx];
        idx += 1;

        match tok {
            [0x00] => {
                let op0 = next_operand(tokens, &mut idx, "LD")?;
                lines.push(format!("LD {}", op0));
            }
            [0x01] => {
                let op0 = next_operand(tokens, &mut idx, "LDI")?;
                lines.push(format!("LDI {}", op0));
            }
            [0x02, 0x02] => {
                let op0 = next_operand(tokens, &mut idx, "LDP")?;
                lines.push(format!("LDP {}", op0));
            }
            [0x02, 0x03] => {
                let op0 = next_operand(tokens, &mut idx, "LDF")?;
                lines.push(format!("LDF {}", op0));
            }
            [0x0C] => {
                let op0 = next_operand(tokens, &mut idx, "AND")?;
                lines.push(format!("AND {}", op0));
            }
            [0x0D] => {
                let op0 = next_operand(tokens, &mut idx, "ANI")?;
                lines.push(format!("ANI {}", op0));
            }
            [0x0E, 0x02] => {
                let op0 = next_operand(tokens, &mut idx, "ANDP")?;
                lines.push(format!("ANDP {}", op0));
            }
            [0x0E, 0x03] => {
                let op0 = next_operand(tokens, &mut idx, "ANDF")?;
                lines.push(format!("ANDF {}", op0));
            }
            [0x10] => {
                let op0 = next_operand(tokens, &mut idx, "OR")?;
                lines.push(format!("OR {}", op0));
            }
            [0x11] => {
                let op0 = next_operand(tokens, &mut idx, "ORI")?;
                lines.push(format!("ORI {}", op0));
            }
            [0x12, 0x02] => {
                let op0 = next_operand(tokens, &mut idx, "ORP")?;
                lines.push(format!("ORP {}", op0));
            }
            [0x12, 0x03] => {
                let op0 = next_operand(tokens, &mut idx, "ORF")?;
                lines.push(format!("ORF {}", op0));
            }
            [0x14] => lines.push("ANB".to_string()),
            [0x15] => lines.push("ORB".to_string()),
            [0x1A] => lines.push("MPS".to_string()),
            [0x1B] => lines.push("MRD".to_string()),
            [0x1C] => lines.push("MPP".to_string()),
            [0x20] => {
                let op0 = next_operand(tokens, &mut idx, "OUT")?;
                lines.push(format!("OUT {}", op0));
            }
            [0x21, _] => {
                let op0 = next_operand(tokens, &mut idx, "OUT")?;
                let op1 = next_operand(tokens, &mut idx, "OUT")?;
                lines.push(format!("OUT {} {}", op0, op1));
            }
            [0x22] | [0x23, 0x02] => {
                let op0 = next_operand(tokens, &mut idx, "SET")?;
                lines.push(format!("SET {}", op0));
            }
            [0x24] | [0x23, 0x03] | [0x25, _] => {
                let op0 = next_operand(tokens, &mut idx, "RST")?;
                lines.push(format!("RST {}", op0));
            }
            [0x34] => {
                lines.push("END".to_string());
                break;
            }
            &[group, sub, code] => {
                let arity = (sub as usize).saturating_sub(1) / 2;
                let mut ops = Vec::with_capacity(arity);
                for _ in 0..arity {
                    if let Some(op_tok) = tokens.get(idx) {
                        idx += 1;
                        match decode_gxw_operand(op_tok) {
                            Ok(s) => ops.push(s),
                            Err(_) => ops.push(format!("{:02X?}", op_tok)),
                        }
                    } else {
                        break;
                    }
                }
                if let Some(mnemonic) = lookup_applied_mnemonic(group, sub, code) {
                    if ops.is_empty() {
                        lines.push(mnemonic.to_string());
                    } else {
                        lines.push(format!("{} {}", mnemonic, ops.join(" ")));
                    }
                } else {
                    let warn = format!(
                        "Unsupported GXW opcode [{:02X} {:02X} {:02X}] (operands: {})",
                        group,
                        sub,
                        code,
                        ops.join(", ")
                    );
                    warnings.push(warn.clone());
                    lines.push(format!("(* {} *)", warn));
                }
            }
            other => {
                let warn = format!("Unsupported GXW token {:02X?}", other);
                warnings.push(warn.clone());
                lines.push(format!("(* {} *)", warn));
            }
        }
    }

    if !lines.last().is_some_and(|l| l == "END") {
        lines.push("END".to_string());
    }

    Ok((lines.join("\n"), warnings))
}

// ============================================================================
// Optional COMMENT.qcd Device Comment Extractor (best-effort)
// ============================================================================

fn format_qcd_device(dev_code: u16, dev_num: u32) -> Option<String> {
    match dev_code {
        0x009C => Some(format!("X{:o}", dev_num)),
        0x009D => Some(format!("Y{:o}", dev_num)),
        0x0090 => Some(format!("M{}", dev_num)),
        0x0098 => Some(format!("S{}", dev_num)),
        0x00A8 => Some(format!("D{}", dev_num)),
        0x00C2 => Some(format!("T{}", dev_num)),
        0x00C5 => Some(format!("C{}", dev_num)),
        _ => None,
    }
}

fn parse_comment_qcd(data: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // Standard GX Works2 COMMENT.qcd header has section length at 0x32,
    // group count (u16) at 0x3A, and device groups starting at 0x3C.
    if data.len() < 0x3C {
        return out;
    }
    let Ok(group_count) = read_u16_le(data, 0x3A) else {
        return out;
    };
    let mut pos = 0x3C;
    for _ in 0..group_count {
        if pos + 10 > data.len() {
            break;
        }
        let Ok(dev_code) = read_u16_le(data, pos) else {
            break;
        };
        let Ok(start_no) = read_u32_le(data, pos + 2) else {
            break;
        };
        let Ok(entry_count) = read_u32_le(data, pos + 6) else {
            break;
        };
        pos += 10;

        if entry_count > 65536 {
            break;
        }
        for _ in 0..entry_count {
            if pos + 8 > data.len() {
                return out;
            }
            let Ok(offset) = read_u32_le(data, pos) else {
                return out;
            };
            let Ok(char_len) = read_u32_le(data, pos + 4) else {
                return out;
            };
            pos += 8;
            let byte_len = match (char_len as usize).checked_mul(2) {
                Some(n) if n <= 4096 && pos + n <= data.len() => n,
                _ => return out,
            };
            let text = decode_utf16le_lossy(&data[pos..pos + byte_len])
                .trim_end_matches('\0')
                .trim()
                .to_string();
            pos += byte_len;

            if !text.is_empty() {
                if let Some(dev_no) = start_no.checked_add(offset) {
                    if let Some(addr) = format_qcd_device(dev_code, dev_no) {
                        out.push((addr, text));
                    }
                }
            }
        }
    }
    out
}

fn apply_device_comments(prog: &mut LadderProgram, comments: &[(String, String)]) {
    if comments.is_empty() {
        return;
    }

    let mut comment_map: HashMap<String, String> = HashMap::new();
    for (addr, comment) in comments {
        let canon = LadderProgram::canonical_address(addr);
        if prog.symbols.get_record(&canon).is_none() {
            prog.symbols.set_symbol(&canon, "", Some(comment));
        }
        comment_map.insert(canon.to_ascii_uppercase(), comment.clone());
    }

    fn enrich(elements: &mut [LadderElement], map: &HashMap<String, String>) {
        for el in elements {
            if el.element_type == TypeTag::Branch {
                for path in &mut el.branch_paths {
                    enrich(path, map);
                }
            } else if el.comment.is_empty() {
                let canon = LadderProgram::canonical_address(&el.name).to_ascii_uppercase();
                if let Some(c) = map.get(&canon) {
                    el.comment = c.clone();
                }
            }
        }
    }

    for rung in &mut prog.rungs {
        enrich(&mut rung.elements, &comment_map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx_compiler::{compile_ladder_to_fx, decompile_fx_to_ladder};
    use crate::ladder::{CoilMode, ContactMode, FxFuncOp};
    use crate::validator::validate_program;

    fn collect_flat_elements<'a>(els: &'a [LadderElement], out: &mut Vec<&'a LadderElement>) {
        for el in els {
            if el.element_type == TypeTag::Branch {
                for path in &el.branch_paths {
                    collect_flat_elements(path, out);
                }
            } else {
                out.push(el);
            }
        }
    }

    #[test]
    fn import_real_car_count_loop_gxw() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let gxw_path = manifest_dir.join("../../docs/Car_Count_loop.gxw");

        let (prog, report) = parse_gxw_file(&gxw_path)
            .unwrap_or_else(|e| panic!("parse_gxw_file failed: {}", e));

        assert_eq!(report.project_name, "Car_Count_loop");
        assert_eq!(report.hardware, FX3U_HARDWARE_NAME);
        assert!(
            report.warnings.is_empty(),
            "Expected zero import warnings, got: {:?}",
            report.warnings
        );
        assert_eq!(report.rung_count, 21);
        assert_eq!(prog.rungs.len(), 21);
        assert_eq!(prog.hardware, FX3U_HARDWARE_NAME);

        // Rung 0: M8002 driving parallel MOV H8081 D8120 & MOV H100 D8129
        let mut r0 = Vec::new();
        collect_flat_elements(&prog.rungs[0].elements, &mut r0);
        assert!(
            r0.iter()
                .any(|e| e.element_type == TypeTag::Contact && e.name == "M8002"),
            "Rung 0 should contain contact M8002: {:?}",
            r0
        );
        assert!(
            r0.iter().any(|e| {
                e.element_type == TypeTag::FxFunc
                    && e.fx_func.as_ref().is_some_and(|f| {
                        f.op == FxFuncOp::Mov
                            && f.args.first().map(String::as_str) == Some("H8081")
                            && f.args.get(1).map(String::as_str) == Some("D8120")
                    })
            }),
            "Rung 0 should contain MOV H8081 D8120: {:?}",
            r0
        );
        assert!(
            r0.iter().any(|e| {
                e.element_type == TypeTag::FxFunc
                    && e.fx_func.as_ref().is_some_and(|f| {
                        f.op == FxFuncOp::Mov
                            && f.args.first().map(String::as_str) == Some("H100")
                            && f.args.get(1).map(String::as_str) == Some("D8129")
                    })
            }),
            "Rung 0 should contain MOV H100 D8129: {:?}",
            r0
        );

        // Rung 13: M4, ANDP M8013, SET M8122, MOV D0 D2, TO H106 H0 D1000 H1
        let mut r13 = Vec::new();
        collect_flat_elements(&prog.rungs[13].elements, &mut r13);
        assert!(r13
            .iter()
            .any(|e| e.element_type == TypeTag::Contact && e.name == "M4"));
        assert!(r13.iter().any(|e| {
            e.element_type == TypeTag::Contact
                && e.name == "M8013"
                && e.contact_mode == ContactMode::RisingEdge
        }));
        assert!(r13.iter().any(|e| {
            e.element_type == TypeTag::Coil
                && e.name == "M8122"
                && e.coil_mode == CoilMode::SetLatch
        }));
        assert!(r13.iter().any(|e| {
            e.element_type == TypeTag::FxFunc
                && e.fx_func.as_ref().is_some_and(|f| {
                    f.op == FxFuncOp::Mov
                        && f.args[0] == "D0"
                        && f.args[1] == "D2"
                })
        }));
        assert!(r13.iter().any(|e| {
            e.element_type == TypeTag::FxFunc
                && e.fx_func.as_ref().is_some_and(|f| {
                    f.op == FxFuncOp::To
                        && f.args[0] == "H106"
                        && f.args[1] == "H0"
                        && f.args[2] == "D1000"
                        && f.args[3] == "H1"
                })
        }));

        // Rung 15: M4 driving branched MPS/MPP with T0 (1000ms) and INC D1000
        assert!(
            prog.rungs[15]
                .elements
                .iter()
                .any(|e| e.element_type == TypeTag::Branch && e.branch_paths.len() == 2),
            "Rung 15 should contain a 2-path MPS/MPP branch: {:?}",
            prog.rungs[15].elements
        );
        let mut r15 = Vec::new();
        collect_flat_elements(&prog.rungs[15].elements, &mut r15);
        assert!(r15
            .iter()
            .any(|e| e.element_type == TypeTag::Contact && e.name == "M4"));
        assert!(r15.iter().any(|e| {
            e.element_type == TypeTag::Ton && e.name == "T0" && e.preset_value == 1000
        }));
        assert!(r15.iter().any(|e| {
            e.element_type == TypeTag::FxFunc
                && e.fx_func.as_ref().is_some_and(|f| {
                    f.op == FxFuncOp::Inc && f.args[0] == "D1000"
                })
        }));

        // Validation must pass with zero errors
        let val = validate_program(&prog);
        assert_eq!(
            val.error_count(),
            0,
            "Expected zero validation errors, got: {:?}",
            val.issues
        );
        assert!(val.can_compile());

        // Compile to FX bytecode and round-trip through decompiler
        let compiled = compile_ladder_to_fx(&prog)
            .unwrap_or_else(|e| panic!("compile_ladder_to_fx failed: {}", e));
        assert!(!compiled.bytes.is_empty());

        let decompiled = decompile_fx_to_ladder(&compiled.bytes, &prog.hardware)
            .unwrap_or_else(|e| panic!("decompile_fx_to_ladder failed: {}", e));
        assert_eq!(decompiled.rungs.len(), prog.rungs.len());

        // GX Works2 step count * 2 must match compiled FX bytecode length
        let (_steps, total_steps) = IlParser::export_gx_works2_steps(&prog)
            .unwrap_or_else(|e| panic!("export_gx_works2_steps failed: {}", e));
        assert_eq!(total_steps * 2, compiled.bytes.len());
    }

    #[test]
    fn rejects_invalid_non_cfbf_bytes() {
        assert!(parse_gxw_bytes(b"").is_err());
        assert!(parse_gxw_bytes(b"NOT A GXW FILE").is_err());
        assert!(parse_gxw_bytes(&vec![0xAA; 1024]).is_err());
    }

    #[test]
    fn rejects_corrupted_cfbf_huge_difat_count() {
        let mut buf = vec![0u8; 512];
        buf[..8].copy_from_slice(&CFBF_MAGIC);
        buf[30..32].copy_from_slice(&9u16.to_le_bytes()); // sector_shift = 9 (512B)
        buf[32..34].copy_from_slice(&6u16.to_le_bytes()); // mini_shift = 6 (64B)
        buf[68..72].copy_from_slice(&0u32.to_le_bytes()); // first_difat_sec = 0
        buf[72..76].copy_from_slice(&u32::MAX.to_le_bytes()); // difat_sec_count = u32::MAX
        assert!(parse_gxw_bytes(&buf).is_err());
    }
}
