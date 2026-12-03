fn main() {
    let args: Vec<String> = std::env::args().collect();
    println!("argc={} argv={:?}", args.len(), args);
    println!("env HOME set: {}", std::env::var_os("HOME").is_some());
}
