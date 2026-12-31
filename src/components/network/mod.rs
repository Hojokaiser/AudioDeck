//! Network speakers: how far behind each way of sending plays, and how good live sound is. The senders themselves are in `cast`.

use super::Data;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delay { pub live: u32, pub live_to_group: u32, pub own_group: u32, pub airplay: u32, pub buffered: u32, pub receive: u32 }
#[derive(Debug, Deserialize)]
pub struct Network { pub delay: Delay, pub opus: u32, pub aac: u32 }
static DATA: Data<Network> = Data::new("network");
pub fn data() -> std::sync::Arc<Network> { DATA.get() }
pub fn forget() { DATA.forget(); }

pub fn check(text: &str) -> Result<(), String> {
    let n: Network = super::parse(text)?;
    let d = &n.delay;
    if [d.live, d.live_to_group, d.own_group].iter().any(|x| !(50..=2000).contains(x)) || !(250..=4000).contains(&d.airplay) || !(1000..=30000).contains(&d.buffered) || !(10..=1000).contains(&d.receive) { return Err("a delay is out of range".into()); }
    if !(32_000..=510_000).contains(&n.opus) || ![96_000, 128_000, 160_000, 192_000].contains(&n.aac) { return Err("a quality is out of range".into()); }
    Ok(())
}
