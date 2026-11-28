use std::path::Path;

use tile_core::imaging;

/// Stored as 300x200 with a red square at the stored top-left and EXIF
/// orientation 6 (rotate 90° CW). After loading it must be upright: 200x300
/// with the red square at the top-right.
#[test]
fn applies_exif_orientation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/exif_orientation_6.jpg");
    let img = imaging::load(&path).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (200, 300));

    let top_right = img.get_pixel(200 - 10, 10);
    let top_left = img.get_pixel(10, 10);
    assert!(
        top_right[0] > 200 && top_right[2] < 80,
        "marker not at top-right: {top_right:?}"
    );
    assert!(top_left[0] < 100, "top-left should be blue: {top_left:?}");
}
