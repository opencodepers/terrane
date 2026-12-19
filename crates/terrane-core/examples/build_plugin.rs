//! Build a `.wasm` plugin from a `.wat` source file.
//!
//! Usage: `cargo run -p terrane-core --example build_plugin -- in.wat out.wasm`

use std::env;
use std::fs;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: build_plugin <input.wat> <output.wasm>");
        std::process::exit(2);
    }
    let text = fs::read_to_string(&args[1]).expect("read wat input");
    let wasm = wat::parse_str(&text).expect("compile wat to wasm");
    fs::write(&args[2], &wasm).expect("write wasm output");
    println!("{} -> {} ({} bytes)", args[1], args[2], wasm.len());
}
