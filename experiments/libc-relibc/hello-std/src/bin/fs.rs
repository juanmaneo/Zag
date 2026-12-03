use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};

fn main() {
    let path = std::env::temp_dir().join("zag-relibc-fs-probe.txt");
    {
        let mut f = fs::File::create(&path).expect("create");
        f.write_all(b"relibc std fs probe\n").expect("write");
    }
    let meta = fs::metadata(&path).expect("metadata");
    println!("len={} is_file={}", meta.len(), meta.is_file());
    let mut f = fs::File::open(&path).expect("open");
    f.seek(SeekFrom::Start(7)).expect("seek");
    let mut s = String::new();
    f.read_to_string(&mut s).expect("read");
    print!("tail={s}");
    let _ = fs::remove_file(&path);
}
