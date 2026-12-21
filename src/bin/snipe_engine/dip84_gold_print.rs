// dip84: prints the golden body's transcript + digest (run in the dip83 throwaway worktree: the reference)
use super::*;
#[path = "dip84_golden_body.rs"]
mod body;
#[test]
fn dip84_gold_print() {
    let t = body::golden84();
    println!("{t}");
    println!("DIP84_GOLDEN {}", body::golden84_digest());
}
