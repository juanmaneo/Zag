use std::panic::catch_unwind;

#[inline(never)]
fn raise_probe_panic() {
    panic!("unwind probe");
}

fn main() {
    assert!(
        matches!(catch_unwind(raise_probe_panic), Err(payload)
            if payload.downcast_ref::<&str>() == Some(&"unwind probe")),
        "catch_unwind should return the original panic payload"
    );
    println!("caught unwind probe");
}
