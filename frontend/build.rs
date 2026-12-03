fn main() {
    println!("cargo:rerun-if-env-changed=MARKT_API_BASE_URL");
    if let Ok(base) = std::env::var("MARKT_API_BASE_URL") {
        println!("cargo:rustc-env=MARKT_API_BASE_URL={base}");
    }
}
