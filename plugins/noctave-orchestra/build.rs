use std::{env, path::PathBuf};
fn main() {
    // Bake at editor resolution so changing sections only uploads a small
    // RGB slice. No file access or PNG decoding in a running instrument.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for key in [
        "hall",
        "strings",
        "winds",
        "brass",
        "voices",
        "percussion",
        "harp",
        "keys",
        "mallets",
    ] {
        let file = format!("art/{key}.png");
        println!("cargo:rerun-if-changed={file}");
        let image = image::open(&file)
            .unwrap()
            .resize_to_fill(798, 238, image::imageops::FilterType::Lanczos3)
            .into_rgb8();
        std::fs::write(out.join(format!("{key}.rgb")), image.as_raw()).unwrap();
    }
}
