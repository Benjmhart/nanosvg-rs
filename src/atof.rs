//! Locale-independent numeric parsing matching the C implementation.

pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | 0)
}

pub(crate) fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

fn c_str(s: &[u8]) -> &[u8] {
    match s.iter().position(|&b| b == 0) {
        Some(i) => &s[..i],
        None => s,
    }
}

/// Mimics `strtol`/`strtoll` base 10 with saturation.
/// Returns (value, end_index, converted). The input is a C string slice.
pub(crate) fn scan_i64(s: &[u8], start: usize) -> (i64, usize, bool) {
    let s = c_str(s);
    let mut i = start;
    while i < s.len() && is_space(s[i]) && s[i] != 0 {
        i += 1;
    }
    let neg = if i < s.len() && s[i] == b'-' {
        i += 1;
        true
    } else if i < s.len() && s[i] == b'+' {
        i += 1;
        false
    } else {
        false
    };
    let digit_start = i;
    let limit: u128 = if neg {
        9_223_372_036_854_775_808
    } else {
        9_223_372_036_854_775_807
    };
    let mut val: u128 = 0;
    let mut overflow = false;
    while i < s.len() && is_digit(s[i]) {
        let d = (s[i] - b'0') as u128;
        if !overflow {
            if val > (limit - d) / 10 {
                overflow = true;
            } else {
                val = val * 10 + d;
            }
        }
        i += 1;
    }
    if i == digit_start {
        return (0, start, false);
    }
    if overflow {
        return (if neg { i64::MIN } else { i64::MAX }, i, true);
    }
    if neg {
        if val == 9_223_372_036_854_775_808 {
            (i64::MIN, i, true)
        } else {
            (-(val as i64), i, true)
        }
    } else {
        (val as i64, i, true)
    }
}

/// Port of `nsvg__atof`.
pub(crate) fn atof(s: &[u8]) -> f64 {
    let s = c_str(s);
    let mut cur = 0usize;
    let mut res: f64 = 0.0;
    let mut sign: f64 = 1.0;
    let mut has_int = false;
    let mut has_frac = false;

    if cur < s.len() && s[cur] == b'+' {
        cur += 1;
    } else if cur < s.len() && s[cur] == b'-' {
        sign = -1.0;
        cur += 1;
    }

    if cur < s.len() && is_digit(s[cur]) {
        let (int_part, end, conv) = scan_i64(s, cur);
        if conv && cur != end {
            res = int_part as f64;
            has_int = true;
            cur = end;
        }
    }

    if cur < s.len() && s[cur] == b'.' {
        cur += 1;
        if cur < s.len() && is_digit(s[cur]) {
            let (frac_part, end, conv) = scan_i64(s, cur);
            if conv && cur != end {
                res += (frac_part as f64) / 10.0_f64.powf((end - cur) as f64);
                has_frac = true;
                cur = end;
            }
        }
    }

    if !has_int && !has_frac {
        return 0.0;
    }

    if cur < s.len() && (s[cur] == b'e' || s[cur] == b'E') {
        cur += 1;
        let (exp_part, end, conv) = scan_i64(s, cur);
        if conv && cur != end {
            res *= 10.0_f64.powf(exp_part as f64);
        }
    }

    res * sign
}

/// Port of `nsvg__parseNumber`.
/// Writes at most `out.len()-1` bytes plus a NUL and returns the new input
/// index.
pub(crate) fn parse_number(s: &[u8], start: usize, out: &mut [u8]) -> usize {
    let sz = out.len();
    let last = sz.saturating_sub(1);
    let mut i = 0usize;
    let mut p = start;
    let at = |idx: usize| -> u8 { s.get(idx).copied().unwrap_or(0) };
    let mut byte = at(p);

    if byte == b'-' || byte == b'+' {
        if i < last {
            out[i] = byte;
            i += 1;
        }
        p += 1;
        byte = at(p);
    }
    while byte != 0 && is_digit(byte) {
        if i < last {
            out[i] = byte;
            i += 1;
        }
        p += 1;
        byte = at(p);
    }
    if byte == b'.' {
        if i < last {
            out[i] = byte;
            i += 1;
        }
        p += 1;
        byte = at(p);
        while byte != 0 && is_digit(byte) {
            if i < last {
                out[i] = byte;
                i += 1;
            }
            p += 1;
            byte = at(p);
        }
    }
    if (byte == b'e' || byte == b'E') && at(p + 1) != b'm' && at(p + 1) != b'x' {
        if i < last {
            out[i] = byte;
            i += 1;
        }
        p += 1;
        byte = at(p);
        if byte == b'-' || byte == b'+' {
            if i < last {
                out[i] = byte;
                i += 1;
            }
            p += 1;
            byte = at(p);
        }
        while byte != 0 && is_digit(byte) {
            if i < last {
                out[i] = byte;
                i += 1;
            }
            p += 1;
            byte = at(p);
        }
    }
    if i < sz {
        out[i] = 0;
    }
    p
}
