use crate::library::file_ops::write_file_atomic;
use crate::library::presets::Preset;
use crate::render::agx::{hsv_to_rgb, rgb_to_hsv};
use crate::render::color_space::{OutputColorSpace, SRGB, TransferCurve};
use flate2::read::ZlibDecoder;
use glam::{DMat3, DVec3, Vec3};
use regex::Regex;
use serde_json::json;
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::Path;
use tauri::{AppHandle, Manager};

const BASE85: &[u8; 85] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?`'|()[]{}@%$#";
const MAX_TABLE_BYTES: usize = 64 << 20;
const MAX_TABLE_CELLS: usize = 1 << 20;
const LUT_SIZE: usize = 33;

struct LookTable {
    hue_divisions: usize,
    sat_divisions: usize,
    val_divisions: usize,
    entries: Vec<[f32; 3]>,
    srgb_value_encoding: bool,
    fingerprint: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RgbTableDimensions {
    One,
    Three,
}

#[derive(Clone, Copy, Debug)]
enum RgbTableGamma {
    Linear,
    Srgb,
    Power18,
    Power22,
    Rec2020,
}

impl RgbTableGamma {
    fn from_code(code: u32) -> Result<Self, String> {
        Ok(match code {
            0 => Self::Linear,
            1 => Self::Srgb,
            2 => Self::Power18,
            3 => Self::Power22,
            4 => Self::Rec2020,
            code => return Err(format!("Unsupported RGB table gamma {code}")),
        })
    }

    fn encode(self, value: f32) -> f32 {
        match self {
            Self::Linear => value,
            Self::Srgb => TransferCurve::SRGB.encode(value),
            Self::Power18 => TransferCurve::gamma(1.8).encode(value),
            Self::Power22 => TransferCurve::gamma(2.2).encode(value),
            Self::Rec2020 => OutputColorSpace::Rec2020.curve().encode(value),
        }
    }

    fn decode(self, value: f32) -> f32 {
        match self {
            Self::Linear => value,
            Self::Srgb => TransferCurve::SRGB.decode(value),
            Self::Power18 => TransferCurve::gamma(1.8).decode(value),
            Self::Power22 => TransferCurve::gamma(2.2).decode(value),
            Self::Rec2020 => OutputColorSpace::Rec2020.curve().decode(value),
        }
    }
}

#[derive(Debug)]
struct RgbTable {
    dimensions: RgbTableDimensions,
    divisions: usize,
    entries: Vec<[f32; 3]>,
    primaries: OutputColorSpace,
    gamma: RgbTableGamma,
    extend_gamut: bool,
    amount: f32,
    fingerprint: String,
}

enum ProfileTable {
    Look(LookTable),
    Rgb(RgbTable),
    Combined { look: LookTable, rgb: RgbTable },
}

impl ProfileTable {
    fn fingerprint(&self) -> String {
        match self {
            Self::Look(table) => table.fingerprint.clone(),
            Self::Rgb(table) => table.fingerprint.clone(),
            Self::Combined { look, rgb } => blake3::hash(
                format!("look:{}:rgb:{}", look.fingerprint, rgb.fingerprint).as_bytes(),
            )
            .to_hex()
            .to_string(),
        }
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self.pos + len;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or("Lightroom look table is truncated")?;
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }
}

fn decode_base85(encoded: &str) -> Result<Vec<u8>, String> {
    let mut lookup = [u8::MAX; 256];
    for (index, byte) in BASE85.iter().enumerate() {
        lookup[*byte as usize] = index as u8;
    }
    let mut digits = Vec::with_capacity(encoded.len());
    for byte in encoded.bytes().filter(|byte| !byte.is_ascii_whitespace()) {
        let digit = lookup[byte as usize];
        if digit == u8::MAX {
            return Err(format!(
                "Invalid character '{}' in Lightroom look table",
                byte as char
            ));
        }
        digits.push(digit as u64);
    }

    let mut out = Vec::with_capacity(digits.len() / 5 * 4 + 4);
    for chunk in digits.chunks(5) {
        let mut value = 0u64;
        let mut scale = 1u64;
        for digit in chunk {
            value += digit * scale;
            scale *= 85;
        }
        let bytes = value.to_le_bytes();
        out.extend_from_slice(&bytes[..(chunk.len() - 1).min(4)]);
    }
    Ok(out)
}

fn inflate_table(encoded: &str) -> Result<Vec<u8>, String> {
    let bytes = decode_base85(encoded)?;
    if bytes.len() < 6 {
        return Err("Lightroom look table is empty".into());
    }
    let expected = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    if expected > MAX_TABLE_BYTES {
        return Err("Lightroom look table is too large".into());
    }
    let mut raw = Vec::with_capacity(expected);
    ZlibDecoder::new(&bytes[4..])
        .take(MAX_TABLE_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|error| format!("Failed to inflate Lightroom look table: {error}"))?;
    if raw.len() > MAX_TABLE_BYTES || raw.len() != expected {
        return Err("Lightroom look table has an invalid size".into());
    }
    Ok(raw)
}

fn decode_table(encoded: &str) -> Result<LookTable, String> {
    let raw = inflate_table(encoded)?;

    let mut cursor = Cursor { data: &raw, pos: 0 };
    let kind = cursor.u32()?;
    let _version = cursor.u32()?;
    if kind != 0 {
        return Err(format!("Unsupported Lightroom look table type {kind}"));
    }
    let hue_divisions = cursor.u32()? as usize;
    let sat_divisions = cursor.u32()? as usize;
    let val_divisions = cursor.u32()? as usize;
    let cells = hue_divisions
        .checked_mul(sat_divisions)
        .and_then(|count| count.checked_mul(val_divisions))
        .filter(|&count| count <= MAX_TABLE_CELLS);
    let Some(cells) =
        cells.filter(|_| hue_divisions > 0 && sat_divisions >= 2 && val_divisions > 0)
    else {
        return Err("Unsupported Lightroom look table dimensions".into());
    };
    let mut entries = Vec::with_capacity(cells);
    for _ in 0..cells {
        entries.push([cursor.f32()?, cursor.f32()?, cursor.f32()?]);
    }
    let srgb_value_encoding = if cursor.remaining() >= 4 {
        cursor.u32()? == 1
    } else {
        false
    };
    Ok(LookTable {
        hue_divisions,
        sat_divisions,
        val_divisions,
        entries,
        srgb_value_encoding,
        fingerprint: blake3::hash(encoded.as_bytes()).to_hex().to_string(),
    })
}

fn decode_rgb_table(encoded: &str, table_amount: f32) -> Result<RgbTable, String> {
    let raw = inflate_table(encoded)?;
    if raw.len() < 16 {
        return Err("Truncated RGB table".into());
    }
    let word =
        |index: usize| -> u32 { u32::from_le_bytes(raw[index..index + 4].try_into().unwrap()) };
    if word(0) != 1 {
        return Err("Not an RGB table".into());
    }
    if word(4) != 1 {
        return Err(format!("Unsupported RGB table version {}", word(4)));
    }
    let divisions = word(12) as usize;
    let (dimensions, count) = match word(8) {
        1 => {
            if !(2..=4096).contains(&divisions) {
                return Err("Invalid RGB table size".into());
            }
            (RgbTableDimensions::One, divisions)
        }
        3 => {
            if !(2..=64).contains(&divisions) {
                return Err("Invalid RGB table size".into());
            }
            (RgbTableDimensions::Three, divisions * divisions * divisions)
        }
        dimensions => return Err(format!("Unsupported {dimensions}-dimensional RGB table")),
    };
    let end = 16 + count * 6;
    if raw.len() != end + 28 && raw.len() != end + 32 {
        return Err("Invalid RGB table payload size".into());
    }
    if raw.len() == end + 32 && word(end + 28) > 1 {
        return Err("Unsupported RGB table flags".into());
    }
    let primaries = match word(end) {
        0 => OutputColorSpace::Srgb,
        1 => OutputColorSpace::AdobeRgb,
        2 => OutputColorSpace::ProPhotoRgb,
        3 => OutputColorSpace::DisplayP3,
        4 => OutputColorSpace::Rec2020,
        code => return Err(format!("Unsupported RGB table primaries {code}")),
    };
    let gamma = RgbTableGamma::from_code(word(end + 4))?;
    let extend_gamut = match word(end + 8) {
        0 => false,
        1 => true,
        code => return Err(format!("Unsupported RGB table gamut {code}")),
    };
    let real =
        |index: usize| -> f64 { f64::from_le_bytes(raw[index..index + 8].try_into().unwrap()) };
    let bounds = [real(end + 12), real(end + 20)];
    if !bounds.iter().all(|value| value.is_finite())
        || !(0.0..=1.0).contains(&bounds[0])
        || !(1.0..=4.0).contains(&bounds[1])
    {
        return Err("Invalid RGB table amount bounds".into());
    }
    let grid =
        |index: usize| -> u16 { ((index * 0xFFFF + (divisions - 1) / 2) / (divisions - 1)) as u16 };
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let base = 16 + index * 6;
        let indices = match dimensions {
            RgbTableDimensions::One => [index; 3],
            RgbTableDimensions::Three => [
                index / (divisions * divisions),
                index / divisions % divisions,
                index % divisions,
            ],
        };
        let mut entry = [0.0f32; 3];
        for channel in 0..3 {
            let delta = u16::from_le_bytes([raw[base + channel * 2], raw[base + channel * 2 + 1]]);
            entry[channel] = f32::from(delta.wrapping_add(grid(indices[channel]))) / 65535.0;
        }
        entries.push(entry);
    }
    let amount = (table_amount * 1.0).clamp(bounds[0] as f32, bounds[1] as f32);
    Ok(RgbTable {
        dimensions,
        divisions,
        entries,
        primaries,
        gamma,
        extend_gamut,
        amount,
        fingerprint: blake3::hash(format!("rgb:{table_amount}:{encoded}").as_bytes())
            .to_hex()
            .to_string(),
    })
}

fn srgb_encode(value: f64) -> f64 {
    TransferCurve::SRGB.encode(value as f32) as f64
}

fn srgb_decode(value: f64) -> f64 {
    TransferCurve::SRGB.decode(value as f32) as f64
}

impl LookTable {
    fn lookup(&self, hue: f64, sat: f64, value: f64) -> [f64; 3] {
        let hd = self.hue_divisions;
        let sd = self.sat_divisions;
        let vd = self.val_divisions;

        let h_scaled = hue * hd as f64 / 6.0;
        let h0f = h_scaled.floor();
        let hf = h_scaled - h0f;
        let h0 = (h0f as i64).rem_euclid(hd as i64) as usize;
        let h1 = (h0 + 1) % hd;

        let s_scaled = sat.clamp(0.0, 1.0) * (sd - 1) as f64;
        let s0 = (s_scaled.floor() as usize).min(sd - 2);
        let sf = s_scaled - s0 as f64;

        let (v0, v1, vf) = if vd > 1 {
            let v_scaled = value.clamp(0.0, 1.0) * (vd - 1) as f64;
            let v0 = (v_scaled.floor() as usize).min(vd - 2);
            (v0, v0 + 1, v_scaled - v0 as f64)
        } else {
            (0, 0, 0.0)
        };

        let at = |vi: usize, hi: usize, si: usize| self.entries[vi * hd * sd + hi * sd + si];
        let mut out = [0.0; 3];
        for (vi, wv) in [(v0, 1.0 - vf), (v1, vf)] {
            for (hi, wh) in [(h0, 1.0 - hf), (h1, hf)] {
                for (si, ws) in [(s0, 1.0 - sf), (s0 + 1, sf)] {
                    let weight = wv * wh * ws;
                    if weight == 0.0 {
                        continue;
                    }
                    let entry = at(vi, hi, si);
                    for channel in 0..3 {
                        out[channel] += weight * entry[channel] as f64;
                    }
                }
            }
        }
        out
    }

    fn apply(&self, prophoto_linear: Vec3) -> Vec3 {
        let rgb = Vec3::new(
            prophoto_linear.x.max(0.0),
            prophoto_linear.y.max(0.0),
            prophoto_linear.z.max(0.0),
        );
        let hsv = rgb_to_hsv(rgb);
        let hue = hsv.x as f64 * 6.0;
        let sat = hsv.y as f64;
        let value = hsv.z as f64;
        let encoded_value = if self.srgb_value_encoding {
            srgb_encode(value.min(1.0))
        } else {
            value
        };
        let [hue_shift, sat_scale, val_scale] = self.lookup(hue, sat, encoded_value);
        let hue = (hue + hue_shift * 6.0 / 360.0) / 6.0;
        let sat = (sat * sat_scale).clamp(0.0, 1.0);
        let value = if self.srgb_value_encoding {
            srgb_decode((encoded_value * val_scale).clamp(0.0, 1.0)) + (value - value.min(1.0))
        } else {
            value * val_scale
        };
        hsv_to_rgb(Vec3::new(hue as f32, sat as f32, value as f32))
    }
}

fn tetrahedral(at: impl Fn(usize, usize, usize) -> [f32; 3], f: [f32; 3]) -> [f32; 3] {
    let [fr, fg, fb] = f;
    let c000 = at(0, 0, 0);
    let c111 = at(1, 1, 1);
    let (a, b, w) = if fr > fg {
        if fg > fb {
            (at(1, 0, 0), at(1, 1, 0), [fr, fg, fb])
        } else if fr > fb {
            (at(1, 0, 0), at(1, 0, 1), [fr, fb, fg])
        } else {
            (at(0, 0, 1), at(1, 0, 1), [fb, fr, fg])
        }
    } else if fb > fg {
        (at(0, 0, 1), at(0, 1, 1), [fb, fg, fr])
    } else if fb > fr {
        (at(0, 1, 0), at(0, 1, 1), [fg, fb, fr])
    } else {
        (at(0, 1, 0), at(1, 1, 0), [fg, fr, fb])
    };
    std::array::from_fn(|channel| {
        c000[channel]
            + w[0] * (a[channel] - c000[channel])
            + w[1] * (b[channel] - a[channel])
            + w[2] * (c111[channel] - b[channel])
    })
}

impl RgbTable {
    fn lookup(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = self.divisions;
        let scaled = rgb.map(|value| value * (n - 1) as f32);
        let base = scaled.map(|value| (value as usize).min(n - 2));
        let f: [f32; 3] = std::array::from_fn(|channel| scaled[channel] - base[channel] as f32);
        match self.dimensions {
            RgbTableDimensions::One => std::array::from_fn(|channel| {
                let a = self.entries[base[channel]][channel];
                a + (self.entries[base[channel] + 1][channel] - a) * f[channel]
            }),
            RgbTableDimensions::Three => {
                let at = |r: usize, g: usize, b: usize| {
                    self.entries[((base[0] + r) * n + base[1] + g) * n + base[2] + b]
                };
                tetrahedral(at, f)
            }
        }
    }

    fn apply(&self, linear_display: DVec3) -> DVec3 {
        if self.amount == 0.0 {
            return linear_display;
        }
        let into: DMat3 = SRGB.to(self.primaries.rgb());
        let back: DMat3 = self.primaries.rgb().to(SRGB);
        let rgb = into * linear_display;
        let linear = [rgb.x, rgb.y, rgb.z];
        let full: [f64; 3] = linear.map(|value| {
            let sign = if value < 0.0 { -1.0 } else { 1.0 };
            sign * self.gamma.encode(value.abs() as f32) as f64
        });
        let encoded = full.map(|value| value.clamp(0.0, 1.0));
        let looked = self.lookup([encoded[0] as f32, encoded[1] as f32, encoded[2] as f32]);
        let amount = self.amount as f64;
        let out: [f64; 3] = std::array::from_fn(|channel| {
            let value = encoded[channel] + amount * (looked[channel] as f64 - encoded[channel]);
            let value = if self.extend_gamut {
                value + full[channel] - encoded[channel]
            } else {
                value.clamp(0.0, 1.0)
            };
            let sign = if value < 0.0 { -1.0 } else { 1.0 };
            sign * self.gamma.decode(value.abs() as f32) as f64
        });
        back * DVec3::from_array(out)
    }
}

fn bake_cube(title: &str, table: &ProfileTable) -> String {
    let to_prophoto: DMat3 = SRGB.to(OutputColorSpace::ProPhotoRgb.rgb());
    let from_prophoto: DMat3 = OutputColorSpace::ProPhotoRgb.rgb().to(SRGB);
    let sanitized_title = title.replace(['"', '\n', '\r'], " ");
    let mut out = String::with_capacity(LUT_SIZE * LUT_SIZE * LUT_SIZE * 28 + 128);
    let _ = writeln!(out, "TITLE \"{sanitized_title}\"");
    let _ = writeln!(out, "LUT_3D_SIZE {LUT_SIZE}");
    let _ = writeln!(out, "DOMAIN_MIN 0.0 0.0 0.0");
    let _ = writeln!(out, "DOMAIN_MAX 1.0 1.0 1.0");
    let step = 1.0 / (LUT_SIZE - 1) as f64;
    for bi in 0..LUT_SIZE {
        for gi in 0..LUT_SIZE {
            for ri in 0..LUT_SIZE {
                let encoded = [ri as f64 * step, gi as f64 * step, bi as f64 * step];
                let mut linear = DVec3::from_array(encoded.map(srgb_decode));
                match table {
                    ProfileTable::Look(look) => {
                        let prophoto = to_prophoto * linear;
                        let looked = look.apply(Vec3::new(
                            prophoto.x as f32,
                            prophoto.y as f32,
                            prophoto.z as f32,
                        ));
                        linear = from_prophoto
                            * DVec3::new(looked.x as f64, looked.y as f64, looked.z as f64);
                    }
                    ProfileTable::Rgb(rgb) => linear = rgb.apply(linear),
                    ProfileTable::Combined { look, rgb } => {
                        let prophoto = to_prophoto * linear;
                        let looked = look.apply(Vec3::new(
                            prophoto.x as f32,
                            prophoto.y as f32,
                            prophoto.z as f32,
                        ));
                        linear = from_prophoto
                            * DVec3::new(looked.x as f64, looked.y as f64, looked.z as f64);
                        linear = rgb.apply(linear);
                    }
                }
                let output = linear
                    .to_array()
                    .map(|channel| srgb_encode(channel.clamp(0.0, 1.0)));
                let _ = writeln!(out, "{:.6} {:.6} {:.6}", output[0], output[1], output[2]);
            }
        }
    }
    out
}

fn extract_look_table(xmp: &str) -> Result<Option<LookTable>, String> {
    let Some(captures) = Regex::new(r#"crs:LookTable="([^"]+)""#)
        .map_err(|error| error.to_string())?
        .captures(xmp)
    else {
        return Ok(None);
    };
    let uuid = captures.get(1).unwrap().as_str();
    let pattern = format!(r#"crs:Table_{}="([^"]+)""#, regex::escape(uuid));
    let Some(captures) = Regex::new(&pattern)
        .map_err(|error| error.to_string())?
        .captures(xmp)
    else {
        return Err(format!(
            "Lightroom look table {uuid} is not embedded in this preset"
        ));
    };
    decode_table(captures.get(1).unwrap().as_str()).map(Some)
}

fn extract_rgb_table(xmp: &str) -> Result<Option<RgbTable>, String> {
    let Some(captures) = Regex::new(r#"crs:RGBTable="([^"]+)""#)
        .map_err(|error| error.to_string())?
        .captures(xmp)
    else {
        return Ok(None);
    };
    let uuid = captures.get(1).unwrap().as_str();
    let amount = Regex::new(r#"crs:RGBTableAmount="([^"]+)""#)
        .map_err(|error| error.to_string())?
        .captures(xmp)
        .map(|captures| {
            captures
                .get(1)
                .unwrap()
                .as_str()
                .parse::<f32>()
                .ok()
                .filter(|value| value.is_finite() && *value >= 0.0)
                .ok_or_else(|| format!("Invalid RGB table amount for {uuid}"))
        })
        .transpose()?
        .unwrap_or(1.0);
    let pattern = format!(r#"crs:Table_{}="([^"]+)""#, regex::escape(uuid));
    let Some(captures) = Regex::new(&pattern)
        .map_err(|error| error.to_string())?
        .captures(xmp)
    else {
        return Err(format!(
            "Lightroom RGB table {uuid} is not embedded in this preset"
        ));
    };
    decode_rgb_table(captures.get(1).unwrap().as_str(), amount).map(Some)
}

fn extract_profile_table(xmp: &str) -> Result<Option<ProfileTable>, String> {
    let look = extract_look_table(xmp)?;
    let rgb = extract_rgb_table(xmp)?;
    Ok(match (look, rgb) {
        (None, None) => None,
        (Some(look), None) => Some(ProfileTable::Look(look)),
        (None, Some(rgb)) => Some(ProfileTable::Rgb(rgb)),
        (Some(look), Some(rgb)) => Some(ProfileTable::Combined { look, rgb }),
    })
}

fn attach_lightroom_look_in_dir(
    xmp_content: &str,
    preset: &mut Preset,
    lut_dir: &Path,
) -> Result<(), String> {
    let Some(table) = extract_profile_table(xmp_content)? else {
        return Ok(());
    };
    fs::create_dir_all(lut_dir).map_err(|error| error.to_string())?;
    let path = lut_dir.join(format!("{}.cube", &table.fingerprint()[..16]));
    if !path.exists() {
        let cube = bake_cube(&preset.name, &table);
        write_file_atomic(&path, cube.as_bytes()).map_err(|error| error.to_string())?;
    }
    if let Some(adjustments) = preset.adjustments.as_object_mut() {
        adjustments.insert(
            "lutPath".to_string(),
            json!(path.to_string_lossy().into_owned()),
        );
        adjustments.insert("lutIntensity".to_string(), json!(100));
    }
    Ok(())
}

pub fn attach_lightroom_look(
    xmp_content: &str,
    preset: &mut Preset,
    app_handle: &AppHandle,
) -> Result<(), String> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    let lut_dir = data_dir.join("presets").join("xmp-profiles");
    attach_lightroom_look_in_dir(xmp_content, preset, &lut_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::collections::HashSet;
    use std::io::Write;
    use std::path::PathBuf;
    use tempfile::tempdir;

    fn encode_base85(data: &[u8]) -> String {
        let mut out = String::new();
        for chunk in data.chunks(4) {
            let mut value = 0u64;
            for (index, byte) in chunk.iter().enumerate() {
                value |= (*byte as u64) << (index * 8);
            }
            for _ in 0..=chunk.len() {
                out.push(BASE85[(value % 85) as usize] as char);
                value /= 85;
            }
        }
        out
    }

    fn encode_table(raw: &[u8]) -> String {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(raw).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut payload = (raw.len() as u32).to_le_bytes().to_vec();
        payload.extend_from_slice(&compressed);
        let encoded = encode_base85(&payload);
        assert_eq!(decode_base85(&encoded).unwrap(), payload);
        encoded
    }

    fn look_raw(entry: [f32; 3]) -> Vec<u8> {
        let mut raw = Vec::new();
        for word in [0u32, 1, 6, 2, 2] {
            raw.extend_from_slice(&word.to_le_bytes());
        }
        for _ in 0..24 {
            for channel in entry {
                raw.extend_from_slice(&channel.to_le_bytes());
            }
        }
        raw
    }

    fn grid(divisions: usize, index: usize) -> u16 {
        ((index * 0xFFFF + (divisions - 1) / 2) / (divisions - 1)) as u16
    }

    fn rgb_raw(
        dimensions: u32,
        divisions: usize,
        samples: &[[f32; 3]],
        primaries: u32,
        gamma: u32,
        gamut: u32,
        bounds: [f64; 2],
    ) -> Vec<u8> {
        let mut raw = Vec::new();
        for word in [1u32, 1, dimensions, divisions as u32] {
            raw.extend_from_slice(&word.to_le_bytes());
        }
        for (index, sample) in samples.iter().enumerate() {
            let indices = if dimensions == 1 {
                [index; 3]
            } else {
                [
                    index / (divisions * divisions),
                    index / divisions % divisions,
                    index % divisions,
                ]
            };
            for channel in 0..3 {
                let target = (sample[channel].clamp(0.0, 1.0) * 65535.0).round() as u16;
                let delta = target.wrapping_sub(grid(divisions, indices[channel]));
                raw.extend_from_slice(&delta.to_le_bytes());
            }
        }
        for word in [primaries, gamma, gamut] {
            raw.extend_from_slice(&word.to_le_bytes());
        }
        for bound in bounds {
            raw.extend_from_slice(&bound.to_le_bytes());
        }
        raw
    }

    fn identity_samples(divisions: usize) -> Vec<[f32; 3]> {
        (0..divisions * divisions * divisions)
            .map(|index| {
                [
                    (index / (divisions * divisions)) as f32 / (divisions - 1) as f32,
                    (index / divisions % divisions) as f32 / (divisions - 1) as f32,
                    (index % divisions) as f32 / (divisions - 1) as f32,
                ]
            })
            .collect()
    }

    fn look_xmp(uuid: &str, encoded: &str) -> String {
        format!(r#"<rdf:Description crs:LookTable="{uuid}" crs:Table_{uuid}="{encoded}"/>"#)
    }

    fn rgb_xmp(uuid: &str, encoded: &str, amount: Option<f32>) -> String {
        let amount = amount
            .map(|amount| format!(r#" crs:RGBTableAmount="{amount}""#))
            .unwrap_or_default();
        format!(r#"<rdf:Description crs:RGBTable="{uuid}" crs:Table_{uuid}="{encoded}"{amount}/>"#)
    }

    fn combined_xmp(look: &str, rgb: &str) -> String {
        format!(
            r#"<rdf:Description crs:LookTable="LOOK" crs:RGBTable="RGB" crs:Table_LOOK="{look}" crs:Table_RGB="{rgb}"/>"#
        )
    }

    fn preset() -> Preset {
        Preset {
            id: "test".into(),
            name: "Test profile".into(),
            adjustments: json!({}),
            include_masks: None,
            include_crop_transform: None,
            preset_type: Some("look".into()),
        }
    }

    #[test]
    fn rgb_table_decodes_identity_and_honours_amount() {
        let encoded = encode_table(&rgb_raw(3, 3, &identity_samples(3), 2, 2, 0, [0.0, 2.0]));
        let table = decode_rgb_table(&encoded, 1.0).unwrap();
        assert_eq!(table.entries.len(), 27);
        assert_eq!(table.entries[0], [0.0, 0.0, 0.0]);
        let middle = table.entries[13];
        assert!((middle[0] - 0.5).abs() < 1e-4);
        let input = DVec3::new(0.05, 0.25, 0.7);
        let output = table.apply(input);
        assert!((output - input).length() < 2e-3);
        let off = decode_rgb_table(&encoded, 0.0).unwrap();
        assert_eq!(off.apply(input), input);
    }

    #[test]
    fn rgb_table_one_dimensional_lookup_applies_in_table_space() {
        let samples = [[0.0, 0.0, 0.0], [0.5, 0.5, 0.5], [1.0, 1.0, 1.0]];
        let encoded = encode_table(&rgb_raw(1, 3, &samples, 0, 0, 0, [0.0, 2.0]));
        let table = decode_rgb_table(&encoded, 1.0).unwrap();
        assert_eq!(table.dimensions, RgbTableDimensions::One);
        assert_eq!(table.entries.len(), 3);
        let output = table.apply(DVec3::new(0.5, 0.25, 0.75));
        assert!((output - DVec3::new(0.5, 0.25, 0.75)).length() < 1e-4);
    }

    #[test]
    fn rgb_table_blends_and_clips_by_table_gamma_gamut_and_bounds() {
        let samples = [[0.5, 0.5, 0.5]; 8];
        let encoded = encode_table(&rgb_raw(3, 2, &samples, 2, 2, 0, [0.0, 2.0]));
        let half = decode_rgb_table(&encoded, 0.5).unwrap();
        let out = half.apply(DVec3::ZERO);
        let expected = 0.25f64.powf(1.8);
        assert!((out.x - expected).abs() < 1e-5);
        let full = decode_rgb_table(&encoded, 1.0).unwrap();
        assert!((full.apply(DVec3::ZERO).x - 0.5f64.powf(1.8)).abs() < 1e-5);
        let double = decode_rgb_table(&encoded, 2.0).unwrap();
        assert!((double.apply(DVec3::ZERO).x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn rgb_amount_is_read_and_invalid_values_are_refused() {
        let encoded = encode_table(&rgb_raw(3, 2, &identity_samples(2), 2, 2, 0, [0.0, 2.0]));
        assert_eq!(decode_rgb_table(&encoded, 1.0).unwrap().amount, 1.0);
        assert_eq!(
            extract_rgb_table(&rgb_xmp("AAAA", &encoded, Some(0.5)))
                .unwrap()
                .unwrap()
                .amount,
            0.5
        );
        assert!(
            extract_rgb_table(&format!(
                r#"<rdf:Description crs:RGBTable="AAAA" crs:RGBTableAmount="bad" crs:Table_AAAA="{encoded}"/>"#
            ))
            .is_err()
        );
    }

    #[test]
    fn malformed_or_missing_rgb_tables_are_refused() {
        let bad = format!(
            r#"<rdf:Description crs:RGBTable="BAD" crs:Table_BAD="{}"/>"#,
            encode_table(&[0u8; 10])
        );
        assert!(
            extract_rgb_table(&bad)
                .unwrap_err()
                .contains("Truncated RGB table")
        );
        let missing = r#"<rdf:Description crs:RGBTable="MISSING"/>"#;
        assert!(
            extract_rgb_table(missing)
                .unwrap_err()
                .contains("not embedded")
        );
        let bad_primaries = encode_table(&rgb_raw(3, 2, &identity_samples(2), 9, 2, 0, [0.0, 2.0]));
        assert!(
            extract_rgb_table(&rgb_xmp("AAAA", &bad_primaries, None))
                .unwrap_err()
                .contains("primaries")
        );
    }

    #[test]
    fn multiple_profiles_get_distinct_idempotent_cubes() {
        let dir = tempdir().unwrap();
        let lut_dir = dir.path().join("xmp-profiles");
        let look = encode_table(&look_raw([0.0, 1.0, 1.0]));
        let rgb_identity = encode_table(&rgb_raw(3, 2, &identity_samples(2), 2, 2, 0, [0.0, 2.0]));
        let rgb_half = encode_table(&rgb_raw(3, 2, &[[0.5, 0.5, 0.5]; 8], 2, 2, 0, [0.0, 2.0]));
        let cases = [
            ("look", look_xmp("11111111111111111111111111111111", &look)),
            (
                "rgb",
                rgb_xmp("22222222222222222222222222222222", &rgb_identity, None),
            ),
            (
                "rgb amount",
                rgb_xmp("33333333333333333333333333333333", &rgb_half, Some(0.5)),
            ),
            ("combined", combined_xmp(&look, &rgb_identity)),
        ];
        let mut paths = HashSet::new();
        let mut first_path = String::new();
        let mut first_cube = String::new();
        for (index, (label, xmp)) in cases.iter().enumerate() {
            let mut preset = preset();
            preset.name = (*label).to_string();
            attach_lightroom_look_in_dir(xmp, &mut preset, &lut_dir).unwrap();
            let path = preset.adjustments["lutPath"].as_str().unwrap().to_string();
            assert!(paths.insert(path.clone()), "duplicate cube for {label}");
            let cube = fs::read_to_string(&path).unwrap();
            assert_eq!(cube.lines().count(), 4 + LUT_SIZE * LUT_SIZE * LUT_SIZE);
            assert!(cube.starts_with("TITLE \""));
            assert!(cube.contains("LUT_3D_SIZE 33"));
            assert_eq!(preset.adjustments["lutIntensity"], json!(100));
            if index == 0 {
                first_path = path;
                first_cube = cube;
            }
        }
        let mut again = preset();
        attach_lightroom_look_in_dir(&cases[0].1, &mut again, &lut_dir).unwrap();
        assert_eq!(again.adjustments["lutPath"].as_str().unwrap(), first_path);
        assert_eq!(fs::read_to_string(&first_path).unwrap(), first_cube);
        assert_eq!(
            extract_profile_table(&cases[1].1)
                .unwrap()
                .unwrap()
                .fingerprint()
                .len(),
            64
        );
    }

    #[test]
    #[ignore = "requires real profile files; set RAPIDRAW_LIGHTROOM_PROFILE_FILES (path list)"]
    fn real_look_profiles_import_into_distinct_cubes() {
        let files = std::env::var("RAPIDRAW_LIGHTROOM_PROFILE_FILES").unwrap();
        let tmp = tempdir().unwrap();
        let out = std::env::var_os("RAPIDRAW_LIGHTROOM_PROFILE_OUT").map(PathBuf::from);
        let dir = out.as_deref().unwrap_or(tmp.path());
        let mut fingerprints = HashSet::new();
        let mut paths = HashSet::new();
        for file in std::env::split_paths(&files) {
            let xmp = fs::read_to_string(&file).unwrap();
            let table = extract_profile_table(&xmp)
                .unwrap()
                .unwrap_or_else(|| panic!("no profile table in {}", file.display()));
            assert!(
                fingerprints.insert(table.fingerprint()),
                "duplicate profile fingerprint in {}",
                file.display()
            );
            let mut preset = preset();
            preset.name = file.file_stem().unwrap().to_string_lossy().into_owned();
            attach_lightroom_look_in_dir(&xmp, &mut preset, dir).unwrap();
            let path = preset.adjustments["lutPath"].as_str().unwrap().to_string();
            assert!(
                paths.insert(path.clone()),
                "duplicate cube path for {}",
                file.display()
            );
            assert!(
                fs::read_to_string(&path)
                    .unwrap()
                    .contains("LUT_3D_SIZE 33")
            );
        }
        assert_eq!(
            fingerprints.len(),
            4,
            "expected Sony plus three Fujifilm profiles"
        );
    }
}
