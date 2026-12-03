use std::thread;

fn main() {
    let handles: Vec<_> = (0..4u64)
        .map(|i| thread::spawn(move || (0..1000u64).map(|x| x * i).sum::<u64>()))
        .collect();
    let sums: Vec<u64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    println!("thread sums={:?}", sums);
    let name = thread::Builder::new()
        .name("named".into())
        .spawn(|| thread::current().name().map(str::to_owned))
        .unwrap()
        .join()
        .unwrap();
    println!("thread name={:?}", name);
}
