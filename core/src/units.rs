//! Display units. The model is always meters; this only changes how lengths are shown: m, cm, mm, ft (feet and inches)
//! or in. The wording itself is in viewmath, which the window uses too, so a sheet and the screen read the same.

/// Format a length in meters for display in `units`.
pub fn format(m: f64, units: &str) -> String {
    let text = viewmath::units::format(m, viewmath::units::Unit::named(units));
    String::from_utf8_lossy(text.bytes()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(format(3.5052, "ft"), "11' 6\"");
        assert_eq!(format(0.0254 * 5.375, "in"), "5 3/8\"");
        assert_eq!(format(2.5, "m"), "2.50 m");
        assert_eq!(format(0.3, "mm"), "300 mm");
        assert_eq!(format(0.0254 * 7.0, "ft"), "7\"");
        // a fraction of a millimeter shows, as on the screen (this used to say 1 mm)
        assert_eq!(format(0.0008, "mm"), "0.8 mm");
    }
}
