use crate::render::agx::{hsv_to_rgb, rgb_to_hsv};
use crate::render::color_space::{
    PRO_PHOTO_RGB, SRGB, WHITE_D65, WORKING, chromatic_adaptation, chromaticity_to_xyz,
};
use glam::{DMat3, DVec3, Vec3};
use std::sync::atomic::{AtomicBool, Ordering};

static ACR3_APPLIED: AtomicBool = AtomicBool::new(false);

pub fn acr3_active() -> bool {
    if ACR3_APPLIED.load(Ordering::Relaxed) {
        return true;
    }
    let mode = std::env::var("RAPIDRAW_DCP_MODE").unwrap_or_default();
    mode == "acr"
        && std::env::var("RAPIDRAW_DCP_PATH")
            .ok()
            .is_some_and(|path| std::fs::metadata(path).is_ok())
}

const TAG_COLOR_MATRIX_1: u32 = 50721;
const TAG_COLOR_MATRIX_2: u32 = 50722;
const TAG_ILLUMINANT_1: u32 = 50778;
const TAG_ILLUMINANT_2: u32 = 50779;
const TAG_HUE_SAT_DIMS: u32 = 50937;
const TAG_HUE_SAT_DATA_1: u32 = 50938;
const TAG_HUE_SAT_DATA_2: u32 = 50939;
const TAG_FORWARD_MATRIX_1: u32 = 50964;
const TAG_FORWARD_MATRIX_2: u32 = 50965;
const TAG_LOOK_DIMS: u32 = 50981;
const TAG_LOOK_DATA: u32 = 50982;
const TAG_HUE_SAT_ENCODING: u32 = 51107;
const TAG_LOOK_ENCODING: u32 = 51108;

pub struct DcpProfile {
    pub matrix_input: Vec<f32>,
    hsm_1: Option<Table>,
    hsm_2: Option<Table>,
    hsm_mix: f64,
    look: Option<Table>,
    apply_tables: bool,
    apply_tone: bool,
    color_matrix_1: Option<DMat3>,
    color_matrix_2: Option<DMat3>,
    forward_matrix_1: Option<DMat3>,
    forward_matrix_2: Option<DMat3>,
    temperature_1: f64,
    temperature_2: f64,
    rt_work: Option<DMat3>,
}

struct Table {
    hd: usize,
    sd: usize,
    vd: usize,
    entries: Vec<[f32; 3]>,
    srgb_value: bool,
}

impl Table {
    fn lookup(&self, hue: f32, sat: f32, value: f32) -> [f32; 3] {
        let h_scaled = hue * self.hd as f32 / 6.0;
        let h0f = h_scaled.floor();
        let hf = h_scaled - h0f;
        let h0 = (h0f as i64).rem_euclid(self.hd as i64) as usize;
        let h1 = (h0 + 1) % self.hd;
        let s_scaled = sat.clamp(0.0, 1.0) * (self.sd - 1) as f32;
        let s0 = (s_scaled.floor() as usize).min(self.sd - 2);
        let sf = s_scaled - s0 as f32;
        let (v0, v1, vf) = if self.vd > 1 {
            let v_scaled = value.clamp(0.0, 1.0) * (self.vd - 1) as f32;
            let v0 = (v_scaled.floor() as usize).min(self.vd - 2);
            (v0, v0 + 1, v_scaled - v0 as f32)
        } else {
            (0, 0, 0.0)
        };
        let at = |vi: usize, hi: usize, si: usize| self.entries[vi * self.hd * self.sd + hi * self.sd + si];
        let mut out = [0.0f32; 3];
        for (vi, wv) in [(v0, 1.0 - vf), (v1, vf)] {
            for (hi, wh) in [(h0, 1.0 - hf), (h1, hf)] {
                for (si, ws) in [(s0, 1.0 - sf), (s0 + 1, sf)] {
                    let weight = wv * wh * ws;
                    if weight == 0.0 {
                        continue;
                    }
                    let entry = at(vi, hi, si);
                    for channel in 0..3 {
                        out[channel] += weight * entry[channel];
                    }
                }
            }
        }
        out
    }

    fn apply(&self, rgb: Vec3) -> Vec3 {
        self.apply_with(rgb, None)
    }

    fn apply_blend(&self, rgb: Vec3, other: &Table, mix: f64) -> Vec3 {
        self.apply_with(rgb, Some((other, mix.clamp(0.0, 1.0) as f32)))
    }

    fn apply_with(&self, rgb: Vec3, other: Option<(&Table, f32)>) -> Vec3 {
        let rgb = Vec3::new(rgb.x.max(0.0), rgb.y.max(0.0), rgb.z.max(0.0));
        let hsv = rgb_to_hsv(rgb);
        let hue = hsv.x * 6.0;
        let sat = hsv.y;
        let value = hsv.z;
        let encoded_value = if self.srgb_value {
            linear_to_srgb(value.min(1.0))
        } else {
            value.min(1.0)
        };
        let mut color = self.lookup(hue, sat, encoded_value);
        if let Some((other, mix)) = other {
            let alternate = other.lookup(hue, sat, encoded_value);
            for channel in 0..3 {
                color[channel] = color[channel] * mix + alternate[channel] * (1.0 - mix);
            }
        }
        let [sat_scale, val_scale, hue_shift] = color;
        let hue = (hue + hue_shift * 6.0 / 360.0) / 6.0;
        let sat = (sat * sat_scale).clamp(0.0, 1.0);
        let value = if self.srgb_value {
            srgb_to_linear((encoded_value * val_scale).clamp(0.0, 1.0)) + (value - value.min(1.0))
        } else {
            value * val_scale
        };
        hsv_to_rgb(Vec3::new(hue, sat, value))
    }
}

fn linear_to_srgb(value: f32) -> f32 {
    if value <= 0.0031308 {
        12.92 * value
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

struct Tag {
    kind: u16,
    count: u32,
    offset: usize,
}

fn parse_tags(bytes: &[u8]) -> Option<std::collections::HashMap<u32, Tag>> {
    if bytes.len() < 8 || bytes[0..2] != [0x49, 0x49] {
        return None;
    }
    let header = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    let count = u16::from_le_bytes(bytes.get(header..header + 2)?.try_into().ok()?) as usize;
    let mut tags = std::collections::HashMap::new();
    for index in 0..count {
        let base = header + 2 + index * 12;
        let entry = bytes.get(base..base + 12)?;
        let id = u16::from_le_bytes(entry[0..2].try_into().ok()?) as u32;
        let kind = u16::from_le_bytes(entry[2..4].try_into().ok()?);
        let count = u32::from_le_bytes(entry[4..8].try_into().ok()?);
        let unit = match kind {
            1 | 2 => 1usize,
            3 => 2,
            4 | 11 => 4,
            5 | 10 => 8,
            _ => return None,
        };
        let size = count as usize * unit;
        let offset = if size <= 4 {
            base + 8
        } else {
            u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize
        };
        tags.insert(id, Tag { kind, count, offset });
    }
    Some(tags)
}

fn read_u32s(bytes: &[u8], tag: &Tag) -> Option<Vec<u32>> {
    if tag.kind != 4 {
        return None;
    }
    let slice = bytes.get(tag.offset..tag.offset + tag.count as usize * 4)?;
    Some(slice.chunks_exact(4).map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap())).collect())
}

fn read_rationals(bytes: &[u8], tag: &Tag) -> Option<Vec<f64>> {
    let slice = bytes.get(tag.offset..tag.offset + tag.count as usize * 8)?;
    Some(slice.chunks_exact(8).map(|chunk| {
        let numerator = i32::from_le_bytes(chunk[0..4].try_into().unwrap()) as f64;
        let denominator = i32::from_le_bytes(chunk[4..8].try_into().unwrap()) as f64;
        numerator / denominator
    }).collect())
}

fn read_floats(bytes: &[u8], tag: &Tag) -> Option<Vec<f32>> {
    if tag.kind != 11 {
        return None;
    }
    let slice = bytes.get(tag.offset..tag.offset + tag.count as usize * 4)?;
    Some(slice.chunks_exact(4).map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap())).collect())
}

fn read_table(
    bytes: &[u8],
    tags: &std::collections::HashMap<u32, Tag>,
    dims_tag: u32,
    data_tag: u32,
    srgb_value: bool,
) -> Option<Table> {
    let dims = read_u32s(bytes, tags.get(&dims_tag)?)?;
    if dims.len() < 3 {
        return None;
    }
    let (hd, sd, vd) = (dims[0] as usize, dims[1] as usize, dims[2] as usize);
    if hd == 0 || sd < 2 || vd == 0 {
        return None;
    }
    let expected = hd.checked_mul(sd)?.checked_mul(vd)?.checked_mul(3)?;
    let data = read_floats(bytes, tags.get(&data_tag)?)?;
    if data.len() != expected {
        return None;
    }
    let entries = data.chunks_exact(3).map(|cell| [cell[1], cell[2], cell[0]]).collect();
    Some(Table { hd, sd, vd, entries, srgb_value })
}

fn read_encoding(bytes: &[u8], tags: &std::collections::HashMap<u32, Tag>, tag: u32) -> bool {
    tags.get(&tag)
        .and_then(|tag| read_u32s(bytes, tag))
        .and_then(|values| values.first().copied())
        .is_some_and(|value| value != 0)
}

fn read_illuminant(bytes: &[u8], tag: Option<&Tag>) -> Option<u16> {
    let tag = tag?;
    if tag.kind != 3 {
        return None;
    }
    let slice = bytes.get(tag.offset..tag.offset + 2)?;
    Some(u16::from_le_bytes(slice.try_into().ok()?))
}

fn matrix_from_rationals(values: &[f64]) -> Option<DMat3> {
    if values.len() != 9 {
        return None;
    }
    Some(DMat3::from_cols(
        DVec3::new(values[0], values[3], values[6]),
        DVec3::new(values[1], values[4], values[7]),
        DVec3::new(values[2], values[5], values[8]),
    ))
}

fn calibration_temperature(light: u16) -> f64 {
    match light {
        17 | 3 => 2850.0,
        24 => 3200.0,
        23 => 5000.0,
        20 | 1 | 4 | 9 | 18 => 5500.0,
        21 | 19 | 10 => 6500.0,
        22 | 11 => 7500.0,
        _ => 5500.0,
    }
}

fn xy_to_xyz(xy: [f64; 2]) -> DVec3 {
    let x = xy[0].clamp(1.0e-6, 0.999999);
    let y = xy[1].clamp(1.0e-6, 0.999999);
    DVec3::new(x / y, 1.0, (1.0 - x - y) / y)
}

fn xyz_to_xy(xyz: DVec3) -> [f64; 2] {
    let sum = xyz.x + xyz.y + xyz.z;
    if sum > 0.0 {
        [xyz.x / sum, xyz.y / sum]
    } else {
        [0.3457, 0.3585]
    }
}

fn xy_temperature(white_xy: [f64; 2]) -> f64 {
    const TABLE: [[f64; 4]; 31] = [
        [0.0, 0.18006, 0.26352, -0.24341],
        [10.0, 0.18066, 0.26589, -0.25479],
        [20.0, 0.18133, 0.26846, -0.26876],
        [30.0, 0.18208, 0.27119, -0.28539],
        [40.0, 0.18293, 0.27407, -0.30470],
        [50.0, 0.18388, 0.27709, -0.32675],
        [60.0, 0.18494, 0.28021, -0.35156],
        [70.0, 0.18611, 0.28342, -0.37915],
        [80.0, 0.18740, 0.28668, -0.40955],
        [90.0, 0.18880, 0.28997, -0.44278],
        [100.0, 0.19032, 0.29326, -0.47888],
        [125.0, 0.19462, 0.30141, -0.58204],
        [150.0, 0.19962, 0.30921, -0.70471],
        [175.0, 0.20525, 0.31647, -0.84901],
        [200.0, 0.21142, 0.32312, -1.0182],
        [225.0, 0.21807, 0.32909, -1.2168],
        [250.0, 0.22511, 0.33439, -1.4512],
        [275.0, 0.23247, 0.33904, -1.7298],
        [300.0, 0.24010, 0.34308, -2.0637],
        [325.0, 0.24792, 0.34655, -2.4681],
        [350.0, 0.25591, 0.34951, -2.9641],
        [375.0, 0.26400, 0.35200, -3.5814],
        [400.0, 0.27218, 0.35407, -4.3633],
        [425.0, 0.28039, 0.35577, -5.3762],
        [450.0, 0.28863, 0.35714, -6.7262],
        [475.0, 0.29685, 0.35823, -8.5955],
        [500.0, 0.30505, 0.35907, -11.324],
        [525.0, 0.31320, 0.35968, -15.628],
        [550.0, 0.32129, 0.36011, -23.325],
        [575.0, 0.32931, 0.36038, -40.770],
        [600.0, 0.33724, 0.36051, -116.45],
    ];
    let denom = 1.5 - white_xy[0] + 6.0 * white_xy[1];
    let u = 2.0 * white_xy[0] / denom;
    let v = 3.0 * white_xy[1] / denom;
    let mut last_dt = 0.0;
    for index in 1..31 {
        let dv = TABLE[index][3];
        let len = (1.0 + dv * dv).sqrt();
        let du = 1.0 / len;
        let dv = dv / len;
        let uu = u - TABLE[index][1];
        let vv = v - TABLE[index][2];
        let mut dt = -uu * dv + vv * du;
        if dt <= 0.0 || index == 30 {
            if dt > 0.0 {
                dt = 0.0;
            }
            dt = -dt;
            let f = if index == 1 { 0.0 } else { dt / (last_dt + dt) };
            return 1.0e6 / (TABLE[index - 1][0] * f + TABLE[index][0] * (1.0 - f));
        }
        last_dt = dt;
    }
    5000.0
}

fn mix_matrices(a: DMat3, b: DMat3, mix: f64) -> DMat3 {
    if mix >= 1.0 {
        a
    } else if mix <= 0.0 {
        b
    } else {
        a * mix + b * (1.0 - mix)
    }
}

fn make_temperature_mix(white_xy: [f64; 2], temp_1: f64, temp_2: f64) -> f64 {
    if (temp_1 - temp_2).abs() < 1.0e-6 {
        return 0.5;
    }
    let wbtemp = xy_temperature(white_xy);
    if !wbtemp.is_finite() || wbtemp <= 0.0 {
        return 0.5;
    }
    let inv_t = 1.0 / wbtemp;
    let inv_1 = 1.0 / temp_1;
    let inv_2 = 1.0 / temp_2;
    ((inv_t - inv_2) / (inv_1 - inv_2)).clamp(0.0, 1.0)
}

impl DcpProfile {
    pub fn load() -> Option<Self> {
        ACR3_APPLIED.store(false, Ordering::Relaxed);
        let path = std::env::var("RAPIDRAW_DCP_PATH").ok()?;
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                log::error!("Failed to read DCP profile '{}': {}", path, error);
                return None;
            }
        };
        let tags = match parse_tags(&bytes) {
            Some(tags) => tags,
            None => {
                log::error!("Failed to parse DCP profile '{}': malformed header or IFD", path);
                return None;
            }
        };
        let matrix = match tags
            .get(&TAG_FORWARD_MATRIX_2)
            .and_then(|tag| read_rationals(&bytes, tag))
        {
            Some(matrix) => matrix,
            None => {
                log::error!("DCP profile '{}' is missing a readable ForwardMatrix2 tag", path);
                return None;
            }
        };
        if matrix.len() != 9 {
            log::error!(
                "DCP profile '{}' has a ForwardMatrix2 with {} entries; expected 9",
                path,
                matrix.len()
            );
            return None;
        }
        let forward = DMat3::from_cols(
            DVec3::new(matrix[0], matrix[3], matrix[6]),
            DVec3::new(matrix[1], matrix[4], matrix[7]),
            DVec3::new(matrix[2], matrix[5], matrix[8]),
        );
        let determinant = forward.determinant();
        if !determinant.is_finite() || determinant.abs() < 1.0e-12 {
            log::error!("DCP profile '{}' has a singular ForwardMatrix2", path);
            return None;
        }
        let inverse = forward.inverse();
        let mut matrix_input = Vec::with_capacity(9);
        for row in 0..3 {
            for column in 0..3 {
                matrix_input.push(inverse.col(column)[row] as f32);
            }
        }
        let read_matrix = |tag: u32| {
            tags.get(&tag)
                .and_then(|t| read_rationals(&bytes, t))
                .and_then(|v| matrix_from_rationals(&v))
        };
        let color_matrix_1 = read_matrix(TAG_COLOR_MATRIX_1);
        let color_matrix_2 = read_matrix(TAG_COLOR_MATRIX_2);
        let forward_matrix_1 = read_matrix(TAG_FORWARD_MATRIX_1);
        let forward_matrix_2 = read_matrix(TAG_FORWARD_MATRIX_2);
        let temperature_1 = read_illuminant(&bytes, tags.get(&TAG_ILLUMINANT_1))
            .map(calibration_temperature)
            .unwrap_or(2850.0);
        let temperature_2 = read_illuminant(&bytes, tags.get(&TAG_ILLUMINANT_2))
            .map(calibration_temperature)
            .unwrap_or(5000.0);
        let mode = std::env::var("RAPIDRAW_DCP_MODE").unwrap_or_default();
        let apply_tables = !mode.is_empty() && mode != "matrix" && mode != "rtm";
        let apply_tone = mode == "acr";
        let hsm_encoding = read_encoding(&bytes, &tags, TAG_HUE_SAT_ENCODING);
        let look_encoding = read_encoding(&bytes, &tags, TAG_LOOK_ENCODING);
        let profile = Self {
            matrix_input,
            hsm_1: read_table(
                &bytes,
                &tags,
                TAG_HUE_SAT_DIMS,
                TAG_HUE_SAT_DATA_1,
                hsm_encoding,
            ),
            hsm_2: read_table(
                &bytes,
                &tags,
                TAG_HUE_SAT_DIMS,
                TAG_HUE_SAT_DATA_2,
                hsm_encoding,
            ),
            hsm_mix: 0.5,
            look: read_table(&bytes, &tags, TAG_LOOK_DIMS, TAG_LOOK_DATA, look_encoding),
            apply_tables,
            apply_tone,
            color_matrix_1,
            color_matrix_2,
            forward_matrix_1,
            forward_matrix_2,
            temperature_1,
            temperature_2,
            rt_work: None,
        };
        if apply_tone {
            ACR3_APPLIED.store(true, Ordering::Relaxed);
        }
        Some(profile)
    }

    pub fn fingerprint() -> Option<String> {
        let path = std::env::var("RAPIDRAW_DCP_PATH").ok()?;
        let mode = std::env::var("RAPIDRAW_DCP_MODE").unwrap_or_default();
        let stamp = std::fs::metadata(&path).ok().map(|metadata| {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |duration| duration.as_nanos());
            (metadata.len(), modified)
        });
        Some(match stamp {
            Some((len, modified)) => format!("{mode}|{path}|{len}|{modified}"),
            None => format!("{mode}|{path}|unreadable"),
        })
    }

    pub fn set_neutral(&mut self, neutral: &[f32; 4]) {
        let neutral = DVec3::new(neutral[0] as f64, neutral[1] as f64, neutral[2] as f64);
        let max = neutral.max_element();
        if max <= 0.0 {
            return;
        }
        let neutral = neutral / max;
        if let Some(white_xy) = self.neutral_to_xy(neutral) {
            self.hsm_mix = make_temperature_mix(white_xy, self.temperature_1, self.temperature_2);
        }
    }

    fn find_xyz_to_camera(&self, white_xy: [f64; 2]) -> Option<DMat3> {
        let mix = make_temperature_mix(white_xy, self.temperature_1, self.temperature_2);
        let choose = |a: Option<DMat3>, b: Option<DMat3>| match (a, b) {
            (Some(a), Some(b)) => Some(mix_matrices(a, b, mix)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        choose(self.color_matrix_1, self.color_matrix_2)
    }

    fn neutral_to_xy(&self, neutral: DVec3) -> Option<[f64; 2]> {
        let mut last = [0.3457, 0.3585];
        for pass in 0..30 {
            let matrix = self.find_xyz_to_camera(last)?;
            let next_xyz = matrix.inverse() * neutral;
            let mut next_xy = xyz_to_xy(next_xyz);
            if (next_xy[0] - last[0]).abs() + (next_xy[1] - last[1]).abs() < 1.0e-7 {
                return Some(next_xy);
            }
            if pass == 29 {
                next_xy = [(last[0] + next_xy[0]) * 0.5, (last[1] + next_xy[1]) * 0.5];
            }
            last = next_xy;
        }
        Some(last)
    }

    pub fn rt_camera_to_prophoto(&mut self, neutral: &[f32; 4]) -> Option<DMat3> {
        if std::env::var("RAPIDRAW_DCP_MODE").map(|mode| !mode.starts_with("rt")).unwrap_or(true) {
            return None;
        }
        let neutral = DVec3::new(neutral[0] as f64, neutral[1] as f64, neutral[2] as f64);
        let max = neutral.max_element();
        if max <= 0.0 {
            return None;
        }
        let neutral = neutral / max;
        let white_xy = self.neutral_to_xy(neutral)?;
        let mix = make_temperature_mix(white_xy, self.temperature_1, self.temperature_2);
        self.hsm_mix = mix;
        let color_matrix = match (self.color_matrix_1, self.color_matrix_2) {
            (Some(a), Some(b)) => mix_matrices(a, b, mix),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        let fwd = match (self.forward_matrix_1, self.forward_matrix_2) {
            (Some(a), Some(b)) => mix_matrices(a, b, mix),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        let white_xyz = xy_to_xyz(white_xy);
        let camera_white = color_matrix * white_xyz;
        let cam_xyz = (fwd * DMat3::from_diagonal(camera_white).inverse()).inverse();
        let xyz_srgb = SRGB.to_xyz();
        let cam_rgb = cam_xyz * xyz_srgb;
        let mut rows = [[0.0; 3]; 3];
        for row in 0..3 {
            let mut sum = 0.0;
            for column in 0..3 {
                rows[row][column] = cam_rgb.col(column)[row];
                sum += rows[row][column];
            }
            if sum == 0.0 {
                return None;
            }
            for column in 0..3 {
                rows[row][column] /= sum;
            }
        }
        let cam_rgb = DMat3::from_cols(
            DVec3::new(rows[0][0], rows[1][0], rows[2][0]),
            DVec3::new(rows[0][1], rows[1][1], rows[2][1]),
            DVec3::new(rows[0][2], rows[1][2], rows[2][2]),
        );
        let xyz_cam = xyz_srgb * cam_rgb.inverse();
        let xyz_prophoto = PRO_PHOTO_RGB.to_xyz();
        let d65_to_d50 = chromatic_adaptation(
            chromaticity_to_xyz(WHITE_D65),
            chromaticity_to_xyz(PRO_PHOTO_RGB.white),
        );
        let xyz_cam_d50 = d65_to_d50 * xyz_cam;
        let gains = DMat3::from_diagonal(DVec3::new(1.0 / neutral.x, 1.0 / neutral.y, 1.0 / neutral.z));
        let prophoto = xyz_prophoto.inverse() * xyz_cam_d50 * gains;
        self.rt_work = Some(PRO_PHOTO_RGB.to(WORKING));
        Some(prophoto)
    }

    pub fn rt_working_matrix(&self) -> Option<DMat3> {
        self.rt_work
    }

    pub fn rt_to_working(&self, rgb: [f32; 3]) -> [f32; 3] {
        match self.rt_work {
            Some(work) => {
                let value = work * DVec3::new(rgb[0] as f64, rgb[1] as f64, rgb[2] as f64);
                [value.x as f32, value.y as f32, value.z as f32]
            }
            None => rgb,
        }
    }

    pub fn rt_enabled(&self) -> bool {
        self.rt_work.is_some()
    }

    pub fn applies_tables(&self) -> bool {
        self.apply_tables
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        if !self.apply_tables {
            return rgb;
        }
        let mut value = Vec3::from_array(rgb);
        match (&self.hsm_1, &self.hsm_2) {
            (Some(first), Some(second)) => {
                if self.hsm_mix >= 1.0 {
                    value = first.apply(value);
                } else if self.hsm_mix <= 0.0 {
                    value = second.apply(value);
                } else {
                    value = first.apply_blend(value, second, self.hsm_mix);
                }
            }
            (Some(table), None) | (None, Some(table)) => {
                value = table.apply(value);
            }
            (None, None) => {}
        }
        if let Some(look) = &self.look {
            value = look.apply(value);
        }
        if self.apply_tone {
            return crate::decode::acr3_tone::apply_rgb([value.x, value.y, value.z]);
        }
        [value.x, value.y, value.z]
    }
}
