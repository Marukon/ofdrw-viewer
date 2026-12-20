//! OFD `AbbreviatedData` path parser (`S/M`, `L`, `Q`, `B`, `A`, `C`).
//! Converts elliptical arc commands (`A`) to cubic Bezier curves.

use std::f64::consts::PI;

use tiny_skia::{Path, PathBuilder};

#[derive(Debug, Clone)]
enum Token {
    Cmd(char),
    Num(f64),
}

fn tokenize(data: &str) -> Vec<Token> {
    let bytes = data.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b',' {
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() {
            tokens.push(Token::Cmd((b as char).to_ascii_uppercase()));
            i += 1;
            continue;
        }
        // Parse number: [-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?
        let start = i;
        if b == b'+' || b == b'-' {
            i += 1;
        }
        let mut saw_digit = false;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            saw_digit = true;
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                saw_digit = true;
                i += 1;
            }
        }
        if saw_digit {
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                let exp_start = i;
                i += 1;
                if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
                let mut exp_digits = false;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    exp_digits = true;
                    i += 1;
                }
                if !exp_digits {
                    i = exp_start;
                }
            }
            if let Ok(s) = std::str::from_utf8(&bytes[start..i]) {
                if let Ok(v) = s.parse::<f64>() {
                    if v.is_finite() {
                        tokens.push(Token::Num(v));
                        continue;
                    }
                }
            }
        } else {
            i = start + 1;
        }
    }
    tokens
}

fn read_nums(tokens: &[Token], idx: &mut usize, count: usize) -> Option<Vec<f64>> {
    let mut vals = Vec::with_capacity(count);
    while vals.len() < count && *idx < tokens.len() {
        match tokens[*idx] {
            Token::Num(v) => {
                vals.push(v);
                *idx += 1;
            }
            Token::Cmd(_) => break,
        }
    }
    if vals.len() == count {
        Some(vals)
    } else {
        None
    }
}

fn skip_extra_nums(tokens: &[Token], idx: &mut usize) {
    while *idx < tokens.len() {
        if matches!(tokens[*idx], Token::Cmd(_)) {
            break;
        }
        *idx += 1;
    }
}

/// Parse an OFD `AbbreviatedData` string into a `tiny_skia::Path`.
pub fn parse_abbreviated_data(data: &str) -> Option<Path> {
    let tokens = tokenize(data);
    let mut pb = PathBuilder::new();
    let mut idx = 0;
    let mut cur = (0.0f64, 0.0f64);
    let mut start = (0.0f64, 0.0f64);
    let mut started = false;
    let mut has_cmd = false;

    let ensure_started = |pb: &mut PathBuilder, started: &mut bool, cur: &mut (f64, f64), start: &mut (f64, f64)| {
        if !*started {
            pb.move_to(0.0, 0.0);
            *cur = (0.0, 0.0);
            *start = (0.0, 0.0);
            *started = true;
        }
    };

    while idx < tokens.len() {
        let cmd = match tokens[idx] {
            Token::Cmd(c) => {
                idx += 1;
                c
            }
            Token::Num(_) => {
                idx += 1;
                continue;
            }
        };

        match cmd {
            'S' | 'M' => {
                if let Some(v) = read_nums(&tokens, &mut idx, 2) {
                    cur = (v[0], v[1]);
                    start = cur;
                    started = true;
                    has_cmd = true;
                    pb.move_to(cur.0 as f32, cur.1 as f32);
                }
                skip_extra_nums(&tokens, &mut idx);
            }
            'L' => {
                if let Some(v) = read_nums(&tokens, &mut idx, 2) {
                    ensure_started(&mut pb, &mut started, &mut cur, &mut start);
                    cur = (v[0], v[1]);
                    has_cmd = true;
                    pb.line_to(cur.0 as f32, cur.1 as f32);
                }
                skip_extra_nums(&tokens, &mut idx);
            }
            'Q' => {
                if let Some(v) = read_nums(&tokens, &mut idx, 4) {
                    ensure_started(&mut pb, &mut started, &mut cur, &mut start);
                    pb.quad_to(v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32);
                    cur = (v[2], v[3]);
                    has_cmd = true;
                }
                skip_extra_nums(&tokens, &mut idx);
            }
            'B' => {
                if let Some(v) = read_nums(&tokens, &mut idx, 6) {
                    ensure_started(&mut pb, &mut started, &mut cur, &mut start);
                    pb.cubic_to(
                        v[0] as f32,
                        v[1] as f32,
                        v[2] as f32,
                        v[3] as f32,
                        v[4] as f32,
                        v[5] as f32,
                    );
                    cur = (v[4], v[5]);
                    has_cmd = true;
                }
                skip_extra_nums(&tokens, &mut idx);
            }
            'A' => {
                if let Some(v) = read_nums(&tokens, &mut idx, 7) {
                    ensure_started(&mut pb, &mut started, &mut cur, &mut start);
                    let end = (v[5], v[6]);
                    append_arc(
                        &mut pb,
                        cur,
                        v[0],
                        v[1],
                        v[2],
                        v[3] != 0.0,
                        v[4] != 0.0,
                        end,
                    );
                    cur = end;
                    has_cmd = true;
                }
                skip_extra_nums(&tokens, &mut idx);
            }
            'C' => {
                if started {
                    pb.close();
                    cur = start;
                    has_cmd = true;
                }
            }
            _ => {
                skip_extra_nums(&tokens, &mut idx);
            }
        }
    }

    if has_cmd {
        pb.finish()
    } else {
        None
    }
}

/// Endpoint-to-center elliptical arc conversion (SVG spec), split into cubic Beziers.
#[allow(clippy::too_many_arguments)]
fn append_arc(
    pb: &mut PathBuilder,
    p1: (f64, f64),
    rx_in: f64,
    ry_in: f64,
    x_axis_rotation_deg: f64,
    large_arc: bool,
    sweep: bool,
    p2: (f64, f64),
) {
    if (p1.0 - p2.0).abs() < 1e-9 && (p1.1 - p2.1).abs() < 1e-9 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-9 || ry < 1e-9 {
        pb.line_to(p2.0 as f32, p2.1 as f32);
        return;
    }

    let phi = x_axis_rotation_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();

    let dx = (p1.0 - p2.0) * 0.5;
    let dy = (p1.1 - p2.1) * 0.5;
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;

    let mut rx_sq = rx * rx;
    let mut ry_sq = ry * ry;
    let x1p_sq = x1p * x1p;
    let y1p_sq = y1p * y1p;

    // Ensure radii are large enough.
    let lambda = x1p_sq / rx_sq + y1p_sq / ry_sq;
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
        rx_sq = rx * rx;
        ry_sq = ry * ry;
    }

    let denom = rx_sq * y1p_sq + ry_sq * x1p_sq;
    let num = (rx_sq * ry_sq - denom).max(0.0);
    let mut coef = if denom > 1e-12 {
        (num / denom).sqrt()
    } else {
        0.0
    };
    if large_arc == sweep {
        coef = -coef;
    }

    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);

    let cx = cos_phi * cxp - sin_phi * cyp + (p1.0 + p2.0) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (p1.1 + p2.1) * 0.5;

    let vec_angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let det = ux * vy - uy * vx;
        det.atan2(dot)
    };

    let theta1 = vec_angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = vec_angle(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );

    if !sweep && dtheta > 0.0 {
        dtheta -= 2.0 * PI;
    } else if sweep && dtheta < 0.0 {
        dtheta += 2.0 * PI;
    }

    let segments = (dtheta.abs() / (PI * 0.5)).ceil().max(1.0) as usize;
    let step = dtheta / (segments as f64);
    let alpha = (4.0 / 3.0) * (step * 0.25).tan();

    let mut t1 = theta1;
    for _ in 0..segments {
        let t2 = t1 + step;
        let (s1, c1) = t1.sin_cos();
        let (s2, c2) = t2.sin_cos();

        let e1x = cx + rx * cos_phi * c1 - ry * sin_phi * s1;
        let e1y = cy + rx * sin_phi * c1 + ry * cos_phi * s1;
        let e2x = cx + rx * cos_phi * c2 - ry * sin_phi * s2;
        let e2y = cy + rx * sin_phi * c2 + ry * cos_phi * s2;

        let d1x = -rx * cos_phi * s1 - ry * sin_phi * c1;
        let d1y = -rx * sin_phi * s1 + ry * cos_phi * c1;
        let d2x = -rx * cos_phi * s2 - ry * sin_phi * c2;
        let d2y = -rx * sin_phi * s2 + ry * cos_phi * c2;

        pb.cubic_to(
            (e1x + alpha * d1x) as f32,
            (e1y + alpha * d1y) as f32,
            (e2x - alpha * d2x) as f32,
            (e2y - alpha * d2y) as f32,
            e2x as f32,
            e2y as f32,
        );
        t1 = t2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_rect() {
        let p = parse_abbreviated_data("M 0 0 L 10 0 L 10 5 L 0 5 C").unwrap();
        let bounds = p.bounds();
        assert!((bounds.width() - 10.0).abs() < 1e-4);
        assert!((bounds.height() - 5.0).abs() < 1e-4);
    }
}
