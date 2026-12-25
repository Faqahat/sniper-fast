// The live PumpSwap stream: one Yellowstone connection per [[feed]] of the config (the engine's own reader, feeds/grpc_pool.rs), every landed
// transaction once, whichever connection brings it first.
use crate::ev::{event, Tx};
use arbx::config::Feed;
use arbx::pool::PTx;
use rustc_hash::FxHashSet;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct Sh { pub name: String, pub conns: AtomicU64, pub rx: AtomicU64, pub last_rx: AtomicU64, pub dropped: AtomicU64, pub last_err: Mutex<String>, pub lag_us: AtomicU64 }
/// a landed transaction with PumpSwap events; the accounts it names (the buy-back account of a side pool is read from them)
#[derive(Clone, Debug)]
pub struct Msg { pub tx: Tx, pub keys: Vec<arbx::tx::Pk>, pub ok: bool, pub fee: u64, /** the program's error number of one that failed */ pub err: Option<u32> }

/// the engine's decoded update -> ours (None: failed and not our own, or none of the events we read)
pub fn of(x: PTx, me: Option<arbx::tx::Pk>) -> Option<Msg> {
    let mine = me == Some(x.signer);
    if !x.ok && !mine { return None; }
    let evs: Vec<_> = x.evs.iter().filter_map(|(_, r)| event(r)).collect();
    if evs.is_empty() && !mine { return None; }
    Some(Msg { tx: Tx { slot: x.slot, idx: x.idx, sig: x.sig, signer: x.signer, bt: x.t / 1_000_000_000, t: crate::watch::from_wall(x.t), evs }, keys: x.keys, ok: x.ok, fee: x.fee, err: x.err })
}
pub fn start(feeds: &[Feed], me: Option<arbx::tx::Pk>, stop: Arc<AtomicBool>, tx: crossbeam_channel::Sender<Msg>) -> Vec<Arc<Sh>> {
    let mut v = Vec::new();
    for (i, f) in feeds.iter().filter(|f| f.enabled).enumerate() {
        let sh = Arc::new(Sh { name: f.name.clone(), ..Default::default() });
        v.push(sh.clone());
        let (f, stop, tx) = (f.clone(), stop.clone(), tx.clone());
        std::thread::Builder::new().name(format!("lpfeed{i}")).spawn(move || run(f, me, stop, sh, tx)).expect("a feed thread");
    }
    v
}
fn run(f: Feed, me: Option<arbx::tx::Pk>, stop: Arc<AtomicBool>, sh: Arc<Sh>, tx: crossbeam_channel::Sender<Msg>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    let url = f.url.clone().unwrap_or_default();
    let token = f.token().ok().flatten();
    while !stop.load(Relaxed) {
        sh.conns.fetch_add(1, Relaxed);
        // a fault in a reader ends this connection, not the stream
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rt.block_on(arbx::feeds::grpc::pool::pool_once(&url, token.as_deref(), f.token_header.as_deref(), vec![bs58::encode(*arbx::gd::PUMPSWAP).into_string()], &mut |x, lag| {
            if stop.load(Relaxed) { return false; }
            sh.rx.fetch_add(1, Relaxed);
            sh.last_rx.store(crate::watch::from_wall(x.t), Relaxed);
            if let Some(l) = lag { sh.lag_us.store((l.max(0) / 1000) as u64, Relaxed); }
            if let Some(m) = of(x, me) { if tx.try_send(m).is_err() { sh.dropped.fetch_add(1, Relaxed); } }
            true
        })))).unwrap_or_else(|_| Err(anyhow::anyhow!("a fault in the reader")));
        if let Err(e) = r { *sh.last_err.lock().unwrap_or_else(|x| x.into_inner()) = arbx::rpc::scrub(&format!("{e:#}")).chars().take(200).collect(); }
        for _ in 0..10 { if stop.load(Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
    }
}

/// the same transaction from a second connection is dropped
#[derive(Default)]
pub struct Once { seen: FxHashSet<u64>, order: VecDeque<u64> }
impl Once {
    pub fn first(&mut self, sig: &[u8; 64]) -> bool {
        let k = u64::from_le_bytes(sig[..8].try_into().unwrap());
        if !self.seen.insert(k) { return false; }
        self.order.push_back(k);
        if self.order.len() > 300_000 { if let Some(o) = self.order.pop_front() { self.seen.remove(&o); } }
        true
    }
}
