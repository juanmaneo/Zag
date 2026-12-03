use std::cell::Cell;
use std::thread;

thread_local! {
    static COUNTER: Cell<u32> = const { Cell::new(0) };
}

fn main() {
    COUNTER.with(|c| c.set(7));
    let child = thread::spawn(|| {
        let before = COUNTER.with(|c| c.get());
        COUNTER.with(|c| c.set(100));
        (before, COUNTER.with(|c| c.get()))
    })
    .join()
    .unwrap();
    println!("child (before, after)={:?}", child);
    println!("main counter={}", COUNTER.with(|c| c.get()));
}
