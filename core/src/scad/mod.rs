//! OpenSCAD as the third Scripts language (#815). A script in Window › Scripts can be written in OpenSCAD: its source is
//! parsed ([`parser`]) into a syntax tree ([`ast`]), evaluated to geometry, and handed to the engine as faces — the same
//! one-command sandbox as the JavaScript and Ruby languages (no files, no network). Top-level `name = value;` assignments
//! become the sliders and fields other scripts get.
//!
//! The geometry is carried as `csg::Poly` soups and combined with the engine's own solid booleans (`crate::csg`), so the
//! heavy, well-tested boolean code is shared rather than written twice.

pub mod ast;
pub mod eval;
pub mod geom;
pub mod lexer;
pub mod parser;

pub use eval::{run, Run};

#[cfg(test)]
mod tests {
    use super::ast::*;
    use super::parser::parse;

    fn ok(src: &str) -> Vec<Stmt> {
        parse(src).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.message))
    }

    fn vol(src: &str) -> f64 {
        let r = super::run(src, &serde_json::Map::new()).unwrap_or_else(|e| panic!("{src}\n-> {e}"));
        crate::csg::volume(&r.polys)
    }

    fn near(a: f64, b: f64, src: &str) {
        assert!((a - b).abs() <= b.abs() * 0.02 + 1e-6, "{src}: got volume {a}, expected ~{b}");
    }

    #[test]
    fn cube_and_difference_volumes() {
        near(vol("cube([2, 3, 4]);"), 24.0, "cube");
        near(vol("cube(10, center = true);"), 1000.0, "centered cube");
        // a 10-cube with a 10×2×2 bar drilled through loses 10*2*2 = 40
        near(vol("difference() { cube(10); translate([-1, 2, 2]) cube([12, 2, 2]); }"), 960.0, "difference");
    }

    #[test]
    fn sphere_cylinder_and_fn() {
        // an $fn=64 sphere is within a couple percent of the true volume
        near(vol("sphere(r = 5, $fn = 64);"), 4.0 / 3.0 * std::f64::consts::PI * 125.0, "sphere");
        near(vol("cylinder(h = 10, r = 3, $fn = 128);"), std::f64::consts::PI * 9.0 * 10.0, "cylinder");
        // a hexagonal prism: exact area of a regular hexagon of circumradius 2 is 3*sqrt(3)/2 * 4
        near(vol("cylinder(h = 1, r = 2, $fn = 6);"), 3.0 * 3.0_f64.sqrt() / 2.0 * 4.0, "hex prism");
    }

    #[test]
    fn modules_loops_and_extrude() {
        // five unit cubes stacked = volume 5
        near(vol("for (i = [0:4]) translate([0, 0, i]) cube(1);"), 5.0, "loop of cubes");
        // extruding a 2x3 square by 4 = 24
        near(vol("linear_extrude(height = 4) square([2, 3]);"), 24.0, "extrude");
        // a parametric module with a 2D boolean, extruded: area pi*(5^2 - 4^2) * height 2 = 18*pi
        near(vol("$fn = 128; module ring(r, t) difference() { circle(r); circle(r - t); } linear_extrude(2) ring(5, 1);"), 18.0 * std::f64::consts::PI, "ring");
    }

    #[test]
    fn intersection_and_2d_boolean() {
        // two overlapping 10-cubes offset by 5 on x intersect in a 5×10×10 = 500 block
        near(vol("intersection() { cube(10); translate([5, 0, 0]) cube(10); }"), 500.0, "intersection");
    }

    #[test]
    fn rotate_extrude_revolves_a_profile() {
        use std::f64::consts::PI;
        // a rectangle flush to the axis sweeps a solid cylinder: pi*r^2*h
        near(vol("rotate_extrude($fn = 128) square([3, 10]);"), PI * 9.0 * 10.0, "revolved cylinder");
        // a rectangle held off the axis sweeps a ring (Pappus): 2*pi*R_centroid*area
        near(vol("rotate_extrude($fn = 128) translate([5, 0, 0]) square([2, 3]);"), 2.0 * PI * 6.0 * 6.0, "revolved ring");
        // a half turn is half the solid, and its end caps close it
        near(vol("rotate_extrude(angle = 180, $fn = 128) square([3, 10]);"), PI * 9.0 * 10.0 / 2.0, "half revolve");
    }

    #[test]
    fn hull_wraps_its_children() {
        // the hull of two 10-cubes 20 apart fills the gap: a 30x10x10 box
        near(vol("hull() { cube(10); translate([20, 0, 0]) cube(10); }"), 3000.0, "3D hull");
        // the 2D hull of two squares 10 apart is a 12x2 rectangle; extruded 5 -> 120
        near(vol("linear_extrude(5) hull() { square(2); translate([10, 0]) square(2); }"), 120.0, "2D hull");
    }

    #[test]
    fn projection_flattens_to_the_outline() {
        // the shadow of a 2x4x6 box is its 2x4 base; extruded 3 -> 24
        near(vol("linear_extrude(3) projection() cube([2, 4, 6]);"), 24.0, "projection outline");
    }

    #[test]
    fn offset_grows_and_shrinks() {
        use std::f64::consts::PI;
        // growing a 10-square by 1 (round): area = 100 + perimeter*r + pi*r^2 = 100 + 40 + pi
        near(vol("linear_extrude(1) offset(r = 1, $fn = 128) square(10);"), 100.0 + 40.0 + PI, "offset out");
        // shrinking a 10-square by 2 leaves a sharp 6x6 = 36
        near(vol("linear_extrude(1) offset(r = -2, $fn = 128) square(10);"), 36.0, "offset in");
    }

    #[test]
    fn text_traces_glyphs() {
        // laid out left to right with no overlap, four i's have four times one i's area
        let one = vol("linear_extrude(1) text(\"i\", size = 10);");
        let four = vol("linear_extrude(1) text(\"iiii\", size = 10);");
        assert!(one > 0.0, "an 'i' has area");
        near(four, one * 4.0, "four i's");
        // an 'O' is a ring: its outline carries a hole
        let o = super::geom::text("O", 10.0, "left", "baseline", 1.0, 64);
        assert!(o.iter().any(|p| !p.holes.is_empty()), "an 'O' has a hole");
    }

    #[test]
    fn minkowski_sums_convex_shapes() {
        use std::f64::consts::PI;
        // two cubes sum exactly: [0,10]^3 (+) [0,4]^3 = [0,14]^3
        near(vol("minkowski() { cube(10); cube(4); }"), 14.0f64.powi(3), "cube (+) cube");
        // a square rounded by a disk: s^2 + 4*s*r + pi*r^2
        near(vol("linear_extrude(1) minkowski() { square(10); circle(r = 2, $fn = 128); }"), 100.0 + 80.0 + PI * 4.0, "square (+) disk");
        // a non-convex operand is refused for now
        let e = super::run("minkowski() { difference() { cube(10); translate([5, 5, 5]) cube(10); } sphere(1); }", &serde_json::Map::new()).err().unwrap();
        assert!(e.to_string().contains("convex"), "{e}");
    }

    #[test]
    fn deferred_ops_say_so() {
        // resize and surface are still deferred; they report it clearly
        let e = super::run("resize([10, 0, 0]) cube(1);", &serde_json::Map::new()).err().unwrap();
        assert!(e.to_string().contains("resize") && e.to_string().contains("later"), "{e}");
    }

    #[test]
    fn parses_primitives_transforms_and_booleans() {
        let p = ok("difference() { cube([2, 3, 4], center = true); translate([0, 0, -1]) cylinder(h = 6, r = 1); }");
        assert_eq!(p.len(), 1);
        match &p[0] {
            Stmt::Call { name, children, .. } => {
                assert_eq!(name.as_ref(), "difference");
                assert_eq!(children.len(), 2);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_params_modules_functions_and_control() {
        let p = ok("
            width = 10;        // the box width
            function twice(x) = x * 2;
            module slab(t = 1) { cube([width, twice(width), t]); }
            for (i = [0 : 3]) translate([0, 0, i * 2]) slab(t = i + 1);
            if (width > 5) { sphere(r = 2); } else { sphere(r = 1); }
        ");
        assert!(matches!(p[0], Stmt::Assign { .. }));
        assert!(matches!(p[1], Stmt::Function { .. }));
        assert!(matches!(p[2], Stmt::Module { .. }));
        assert!(matches!(p[3], Stmt::For { .. }));
        assert!(matches!(p[4], Stmt::If { .. }));
    }

    #[test]
    fn parses_expressions_ranges_and_comprehensions() {
        ok("x = [for (i = [0:2:10]) if (i % 4 == 0) i, each [1, 2, 3]];");
        ok("f = function(a, b) a < b ? a : b;");
        ok("v = [1, 2, 3]; y = v[0] + v.z * 2 ^ -3;");
        ok("p = let(a = 1, b = a + 1) [a, b];");
        ok("pts = [ for (a = [0:30:330]) [cos(a), sin(a)] ];");
    }

    #[test]
    fn refuses_file_access_and_reports_lines() {
        let e = parse("cube(1);\ninclude <thing.scad>").unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.message.contains("files"), "{}", e.message);
    }
}
