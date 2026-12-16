//! Lengths as people read and type them. The model is always in meters; this words a length in the unit in use, and reads
//! what is typed: `2.5`, `2.5m`, `250cm`, `2500mm`, `8'`, `8ft`, `96"`, `96in`, `10'6"`, `10' 6 1/2"`, or several
//! ("8,12", "8' 12'"). A bare number is in the unit in use.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    M,
    Cm,
    Mm,
    /// feet and inches
    Ft,
    In,
}

const INCH: f64 = 0.0254;

impl Unit {
    /// By its name in a file ("m", "cm", "mm", "ft", "in"); anything else is meters.
    pub fn named(name: &str) -> Unit {
        match name {
            "cm" => Unit::Cm,
            "mm" => Unit::Mm,
            "ft" => Unit::Ft,
            "in" => Unit::In,
            _ => Unit::M,
        }
    }

    /// Meters in one.
    fn meters(self) -> f64 {
        match self {
            Unit::M => 1.0,
            Unit::Cm => 0.01,
            Unit::Mm => 0.001,
            Unit::Ft => 12.0 * INCH,
            Unit::In => INCH,
        }
    }
}

// ---- wording one ----

/// Room for a worded length.
pub struct Text {
    bytes: [u8; 64],
    len: usize,
}

impl Text {
    fn new() -> Text {
        Text { bytes: [0; 64], len: 0 }
    }
    pub fn bytes(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or_default()
    }
    fn push(&mut self, b: u8) {
        if let Some(to) = self.bytes.get_mut(self.len) {
            *to = b;
            self.len += 1;
        }
    }
    fn say(&mut self, s: &str) {
        s.bytes().for_each(|b| self.push(b));
    }
    /// `n`, with a point before its last `places` digits; with `trim`, without the zeros at the end of those.
    fn digits(&mut self, mut n: u64, places: u32, trim: bool) {
        // from the right
        let mut back = [0u8; 24];
        let mut len = 0;
        let mut put = |b: u8| {
            if let Some(to) = back.get_mut(len) {
                *to = b;
                len += 1;
            }
        };
        let mut after = false;
        for _ in 0..places {
            let d = (n % 10) as u8;
            n /= 10;
            if d > 0 || after || !trim {
                put(b'0' + d);
                after = true;
            }
        }
        if after {
            put(b'.');
        }
        loop {
            put(b'0' + (n % 10) as u8);
            n /= 10;
            if n == 0 {
                break;
            }
        }
        back.iter().take(len).rev().for_each(|&b| self.push(b));
    }
    fn whole(&mut self, n: u64) {
        self.digits(n, 0, false);
    }
    /// `x` to `places` decimals (up to 4), the half rounded up, from its exact value (JavaScript's `toFixed`). With
    /// `trim`, without the zeros at the end.
    fn decimal(&mut self, x: f64, places: u32, trim: bool) {
        if x.is_nan() {
            return self.say("NaN");
        }
        if x < 0.0 {
            self.push(b'-');
        }
        // three light days: no length
        if x.abs() >= 1e14 {
            return self.say("Infinity");
        }
        let bits = x.abs().to_bits();
        let (power, mantissa) = ((bits >> 52) as i32, (bits & ((1 << 52) - 1)) | (1 << 52));
        let n = mantissa as u128 * 10u128.pow(places);
        // (1e14 is below 2^52, so there is always a shift down; what is shifted out whole is nothing)
        let down = 1075 - power;
        let n = if (1..=100).contains(&down) { (n + (1 << (down - 1))) >> down } else { 0 };
        self.digits(n as u64, places, trim);
    }
    /// A number of eighths: "5 3/8".
    fn eighths(&mut self, n: u64) {
        let (whole, mut num, mut den) = (n / 8, n % 8, 8);
        while num > 0 && num % 2 == 0 {
            num /= 2;
            den /= 2;
        }
        if whole > 0 || num == 0 {
            self.whole(whole);
        }
        if num > 0 {
            if whole > 0 {
                self.push(b' ');
            }
            self.whole(num);
            self.push(b'/');
            self.whole(den);
        }
    }
}

/// `m` meters, as a label: "2.50 m", "250.0 cm", "0.8 mm", "11' 6\"", "5 3/8\"".
pub fn format(m: f64, unit: Unit) -> Text {
    let mut t = Text::new();
    match unit {
        // under half a centimeter the usual two decimals would read 0.00 m
        Unit::M => {
            t.decimal(m, if m.abs() < 0.005 && m != 0.0 { 4 } else { 2 }, false);
            t.say(" m");
        }
        // below a centimeter there is a second decimal, so 0.08 cm doesn't read "0.1 cm"
        Unit::Cm => {
            t.decimal(m * 100.0, if m.abs() < 0.01 && m != 0.0 { 2 } else { 1 }, false);
            t.say(" cm");
        }
        // whole millimeters stay whole; a fraction shows (0.8 mm), to 0.01 mm
        Unit::Mm => {
            let (mm, near) = (m * 1000.0, (m * 1000.0 + 0.5).floor());
            let whole = (mm - near).abs() < 0.005;
            t.decimal(if whole { near } else { mm }, if whole { 0 } else { 2 }, true);
            t.say(" mm");
        }
        // to the nearest eighth of an inch
        Unit::Ft | Unit::In => {
            let n = (m.abs() / INCH * 8.0 + 0.5) as u64;
            if m < 0.0 {
                t.push(b'-');
            }
            let feet = if unit == Unit::Ft { n / 96 } else { 0 };
            if feet > 0 {
                t.whole(feet);
                t.say("' ");
            }
            t.eighths(n - feet * 96);
            t.push(b'"');
        }
    }
    t
}

// ---- reading what is typed ----

/// Most that is read (bytes): a typed value is short, and a long paste is not one.
pub const MOST: usize = 200;
/// Most of one length.
const MOST_OF_ONE: usize = 64;

/// What was typed, made plain: small letters, one space for each gap and none at the ends, and the feet and inch marks a
/// phone or a Mac makes of ' and " as those.
struct Typed {
    bytes: [u8; MOST],
    len: usize,
}

impl Typed {
    fn new(text: &[u8]) -> Typed {
        let mut t = Typed { bytes: [0; MOST], len: 0 };
        let mut gap = false;
        let mut rest = text;
        while let Some((&b, after)) = rest.split_first() {
            let (b, used) = match rest {
                [0xc2, 0xa0, ..] => (b' ', 2),
                [0xe2, 0x80, 0x80..=0x8a | 0xaf, ..] => (b' ', 3),
                [0xe2, 0x80, 0x98 | 0x99 | 0xb2, ..] => (b'\'', 3),
                [0xe2, 0x80, 0x9c | 0x9d | 0xb3, ..] => (b'"', 3),
                _ => (b.to_ascii_lowercase(), 1),
            };
            rest = if used == 1 { after } else { rest.get(used..).unwrap_or_default() };
            if b.is_ascii_whitespace() || b == 0x0b {
                gap = t.len > 0;
                continue;
            }
            if std::mem::take(&mut gap) {
                t.push(b' ');
            }
            t.push(b);
        }
        t
    }
    fn push(&mut self, b: u8) {
        if let Some(to) = self.bytes.get_mut(self.len) {
            *to = b;
            self.len += 1;
        }
    }
    fn get(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or_default()
    }
}

/// `s` without its space at either end (`Typed` has no longer gaps).
fn trim(s: &[u8]) -> &[u8] {
    let s = s.strip_prefix(b" ").unwrap_or(s);
    s.strip_suffix(b" ").unwrap_or(s)
}

/// Digits with at most one point, at either end or between: "6", "6.5", ".5", "6.".
fn number(s: &[u8]) -> Option<f64> {
    let (mut n, mut under, mut digits, mut point) = (0u64, 0i32, 0, false);
    for &b in s {
        match b {
            b'0'..=b'9' => {
                digits += 1;
                // past what a number holds the digits say nothing more
                if n < 900_000_000_000_000 {
                    n = n * 10 + (b - b'0') as u64;
                    under += point as i32;
                } else {
                    under -= !point as i32;
                }
            }
            b'.' if !point => point = true,
            _ => return None,
        }
    }
    let mut scale = 1.0;
    for _ in 0..under.abs() {
        scale *= 10.0;
    }
    (digits > 0).then(|| if under > 0 { n as f64 / scale } else { n as f64 * scale })
}

/// "6 1/2", "1/2" or "6.5", without a sign.
fn mixed(s: &[u8]) -> Option<f64> {
    let Some(slash) = s.iter().position(|&b| b == b'/') else { return number(s) };
    let (top, bottom) = (s.get(..slash)?, s.get(slash + 1..)?);
    let (whole, top) = match top.iter().position(|&b| b == b' ') {
        Some(i) => (number(top.get(..i)?)?, top.get(i + 1..)?),
        None => (0.0, top),
    };
    // a fraction is of whole numbers, and not of nothing
    if top.contains(&b'.') || bottom.contains(&b'.') {
        return None;
    }
    let (top, bottom) = (number(top)?, number(bottom)?);
    (bottom > 0.0).then_some(whole + top / bottom)
}

fn without<'a>(s: &'a [u8], ends: &[&[u8]]) -> Option<&'a [u8]> {
    ends.iter().find_map(|e| s.strip_suffix(*e))
}

const INCHES: [&[u8]; 4] = [b"\"", b"inches", b"inch", b"in"];

/// One length, made plain, in meters.
fn one(s: &[u8], unit: Unit) -> Option<f64> {
    let s = trim(s);
    if s.is_empty() || s.len() > MOST_OF_ONE {
        return None;
    }
    let (sign, s) = match s.strip_prefix(b"-") {
        Some(s) => (-1.0, s),
        None => (1.0, s),
    };
    // feet, and inches after them: 10'6", 10' 6 1/2", 10ft 6in
    let digits = s.iter().position(|b| !matches!(b, b'0'..=b'9' | b'.')).unwrap_or(s.len());
    let (feet, after) = (s.get(..digits)?, trim(s.get(digits..)?));
    let feet_mark: [&[u8]; 3] = [b"'", b"feet", b"ft"];
    if let Some(inches) = feet_mark.iter().find_map(|f| after.strip_prefix(*f)) {
        let inches = trim(inches);
        let inches = if inches.is_empty() { 0.0 } else { mixed(trim(without(inches, &INCHES).unwrap_or(inches)))? };
        return Some(sign * (number(feet)? * 12.0 + inches) * INCH);
    }
    let (n, unit) = if let Some(n) = without(s, &INCHES) {
        (n, Unit::In)
    } else if let Some(n) = s.strip_suffix(b"mm") {
        (n, Unit::Mm)
    } else if let Some(n) = s.strip_suffix(b"cm") {
        (n, Unit::Cm)
    } else if let Some(n) = s.strip_suffix(b"m") {
        (n, Unit::M)
    } else {
        (s, unit)
    };
    Some(sign * mixed(trim(n))? * unit.meters())
}

/// One typed length, in meters.
pub fn parse(text: &[u8], unit: Unit) -> Option<f64> {
    if text.len() > MOST {
        return None;
    }
    one(Typed::new(text).get(), unit)
}

/// The typed lengths, each given to `found`: "8,12", "8' 12'", "10'6\" 12'". What isn't a length is left out.
pub fn parse_all(text: &[u8], unit: Unit, mut found: impl FnMut(f64)) {
    if text.len() > MOST {
        return;
    }
    let typed = Typed::new(text);
    let s = typed.get();
    let mut say = |part: Option<&[u8]>| {
        if let Some(v) = part.and_then(|p| one(p, unit)) {
            found(v);
        }
    };
    if let Some(comma) = s.iter().position(|b| matches!(b, b',' | b';')) {
        // a decimal comma, as a European keyboard types it, only where SketchUp reads one too: "0,8", ",8", "-0,8",
        // "0,8mm". Anything else with a comma ("8,12", "2,5m", "8m,12m") is a list
        let (before, after) = (s.get(..comma).unwrap_or_default(), s.get(comma + 1..).unwrap_or_default());
        let digits = after.iter().position(|b| !b.is_ascii_digit()).unwrap_or(after.len());
        let mark = trim(after.get(digits..).unwrap_or_default());
        if s.get(comma) == Some(&b',') && matches!(before, b"" | b"0" | b"-" | b"-0") && digits > 0 && matches!(mark, b"" | b"mm" | b"cm" | b"m" | b"in" | b"\"") {
            let mut plain = typed.bytes;
            if let Some(b) = plain.get_mut(comma) {
                *b = b'.';
            }
            return say(plain.get(..typed.len));
        }
        return s.split(|b| matches!(b, b',' | b';')).for_each(|p| say(Some(p)));
    }
    // a new one begins where a number follows a mark ("8' 12'", "2m 3m"), but inches after feet are the same length
    // ("10' 6 1/2\"", as SketchUp reads it)
    let (mut from, mut last) = (0, 0);
    for i in 1..s.len() {
        let next = s.get(i + 1..).unwrap_or_default();
        let next = next.strip_prefix(b"-").unwrap_or(next);
        let next = next.strip_prefix(b".").unwrap_or(next);
        let mark = s.get(i - 1).is_some_and(|b| matches!(b, b'\'' | b'"' | b'a'..=b'z'));
        if s.get(i) == Some(&b' ') && mark && next.first().is_some_and(u8::is_ascii_digit) {
            if !goes_on(s, from, last, i) {
                say(s.get(from..last));
                from = last;
            }
            last = i;
        }
    }
    if !goes_on(s, from, last, s.len()) {
        say(s.get(from..last));
        from = last;
    }
    say(s.get(from..));
}

/// Whether what is at `last..to` is the inches of the feet at `from..last`.
fn goes_on(s: &[u8], from: usize, last: usize, to: usize) -> bool {
    let (feet, inches) = (s.get(from..last).unwrap_or_default(), trim(s.get(last..to).unwrap_or_default()));
    let ends = |s: &[u8], marks: &[&[u8]]| without(s, marks).is_some();
    last == from || (ends(feet, &[b"'", b"ft", b"feet"]) && ends(inches, &INCHES) && !inches.contains(&b'\'') && !inches.starts_with(b"-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(m: f64, unit: Unit) -> String {
        String::from_utf8(format(m, unit).bytes().to_vec()).unwrap()
    }
    fn all(text: &str, unit: Unit) -> Vec<f64> {
        let mut out = vec![];
        parse_all(text.as_bytes(), unit, |v| out.push((v * 1e9).round() / 1e9));
        out
    }

    #[test]
    fn decimals_are_those_of_the_exact_value() {
        for i in -20_000..20_000 {
            let x = i as f64 / 787.4;
            let mut t = Text::new();
            t.decimal(x, 2, false);
            // (Rust rounds an exact half to even; none of these is one)
            assert_eq!(std::str::from_utf8(t.bytes()).unwrap(), std::format!("{x:.2}"));
        }
        assert_eq!(label(0.125, Unit::M), "0.13 m");
        assert_eq!(label(f64::MAX, Unit::M), "Infinity m");
        assert_eq!(label(f64::MIN_POSITIVE, Unit::M), "0.0000 m");
    }

    #[test]
    fn what_is_worded_is_read_back() {
        for i in 1..4000 {
            let m = i as f64 * INCH / 8.0;
            for u in [Unit::Ft, Unit::In] {
                assert!((parse(label(m, u).as_bytes(), Unit::M).unwrap() - m).abs() < 1e-9, "{}", label(m, u));
            }
        }
    }

    #[test]
    fn lists() {
        assert_eq!(all("8,12", Unit::M), [8.0, 12.0]);
        assert_eq!(all("0,8", Unit::Mm), [0.0008]);
        assert_eq!(all("2' 3' 4\" 5'", Unit::M), [0.6096, 1.016, 1.524]);
        assert_eq!(all("", Unit::M), []);
        assert_eq!(all(&"1 ".repeat(99), Unit::M), []);
        // bytes that aren't text
        assert_eq!(parse(&[0xe2, 0x80], Unit::M), None);
    }
}
