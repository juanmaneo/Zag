use std::panic;

fn main() {
    let r = panic::catch_unwind(|| {
        panic!("boom from catch_unwind");
    });
    println!("catch_unwind is_err={}", r.is_err());
    let t = std::thread::spawn(|| panic!("boom in thread")).join();
    println!("thread join is_err={}", t.is_err());
}
