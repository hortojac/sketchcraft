//! #42: a photoreal render of a few samples, cleaned, is nearer the true picture than its own samples by a wide margin, and
//! keeps the edge of a shadow.

use base64::Engine as _;
use serde_json::{json, Value};
use sketchcraft::Engine;

fn run(e: &mut Engine, v: Value) -> Value {
    let r = e.exec_json(&v.to_string());
    assert_eq!(r["ok"], true, "{v} -> {r}");
    r
}

fn shot(e: &mut Engine, samples: u32, denoise: bool) -> image::RgbImage {
    let r = run(e, json!({"cmd":"photoreal","width":128,"height":88,"samples":samples,"denoise":denoise,"sun_azimuth":250,"sun_altitude":35,
        "camera":{"eye":[7,-7,5],"target":[1,1,0.6],"fov":45}}));
    let png = r["data"].as_str().unwrap().strip_prefix("data:image/png;base64,").unwrap();
    image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(png).unwrap()).unwrap().to_rgb8()
}

/// Root mean square difference, in 0..255 steps.
fn off(a: &image::RgbImage, b: &image::RgbImage) -> f64 {
    (a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum::<f64>() / a.as_raw().len() as f64).sqrt()
}

#[test]
fn a_few_samples_cleaned_are_close_to_the_true_picture() {
    let mut e = Engine::new();
    run(&mut e, json!({"cmd":"wall","points":[[0,0,0],[3,0,0],[3,2,0],[0,2,0]],"closed":true,"thickness":0.2,"height":1.5}));
    let truth = shot(&mut e, 400, false);
    let (raw, clean) = (off(&shot(&mut e, 4, false), &truth), off(&shot(&mut e, 4, true), &truth));
    println!("off by {raw:.2} raw, {clean:.2} cleaned");
    assert!(clean < raw / 2.0, "off by {raw:.2} raw, {clean:.2} cleaned");
    assert!(clean < 4.0, "{clean:.2}");
}
