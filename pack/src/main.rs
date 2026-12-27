// Sunbird loads a component, while rustc emits a core WebAssembly module.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let module =
        std::fs::read("target/wasm32-unknown-unknown/release/display_servers_as_channels.wasm")?;
    let component = wit_component::ComponentEncoder::default()
        .module(&module)?
        .validate(true)
        .encode()?;
    std::fs::write("target/display-servers-as-channels.wasm", component)?;
    Ok(())
}
