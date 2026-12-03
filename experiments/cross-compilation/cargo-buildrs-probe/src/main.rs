fn main() {
    println!(
        "build script info: {}",
        include_str!(concat!(env!("OUT_DIR"), "/info.txt"))
    );
    println!("rust arch: {}", std::env::consts::ARCH);
}
