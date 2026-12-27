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

fn decode_table(encoded: &str) -> Result<LookTable, String> {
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

fn bake_cube(title: &str, table: &LookTable) -> String {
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
                let linear = DVec3::from_array(encoded.map(srgb_decode));
                let prophoto = to_prophoto * linear;
                let looked = table.apply(Vec3::new(
                    prophoto.x as f32,
                    prophoto.y as f32,
                    prophoto.z as f32,
                ));
                let result =
                    from_prophoto * DVec3::new(looked.x as f64, looked.y as f64, looked.z as f64);
                let output = result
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

fn attach_lightroom_look_in_dir(
    xmp_content: &str,
    preset: &mut Preset,
    lut_dir: &Path,
) -> Result<(), String> {
    let Some(table) = extract_look_table(xmp_content)? else {
        return Ok(());
    };
    fs::create_dir_all(lut_dir).map_err(|error| error.to_string())?;
    let lut_path = lut_dir.join(format!("{}.cube", &table.fingerprint[..16]));
    if !lut_path.exists() {
        let cube = bake_cube(&preset.name, &table);
        write_file_atomic(&lut_path, cube.as_bytes()).map_err(|error| error.to_string())?;
    }
    if let Some(adjustments) = preset.adjustments.as_object_mut() {
        adjustments.insert(
            "lutPath".to_string(),
            json!(lut_path.to_string_lossy().into_owned()),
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
