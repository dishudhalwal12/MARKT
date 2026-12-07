fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=proto/MarketDataFeedV3.proto");
    prost_build::Config::new().compile_protos(
        &["proto/MarketDataFeedV3.proto"],
        &["proto"],
    )?;
    Ok(())
}
