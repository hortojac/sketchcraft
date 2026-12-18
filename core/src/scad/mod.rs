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
    fn deferred_ops_say_so() {
        let e = super::run("hull() { circle(1); translate([5,0,0]) circle(1); }", &serde_json::Map::new()).err().unwrap();
        assert!(e.to_string().contains("hull") && e.to_string().contains("later"), "{e}");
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
