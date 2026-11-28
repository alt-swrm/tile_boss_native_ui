//! Print which toolkit tier loads: `cargo run -p gdl --example probe [adw|gtk4|gtk3]`.
fn main() {
    let force = std::env::args().nth(1);
    match gdl::init(force.as_deref()) {
        Ok(t) => println!("tier {t:?}, GTK {:?}", gdl::gtk_version()),
        Err(e) => {
            println!("error: {e}");
            std::process::exit(1);
        }
    }
}
