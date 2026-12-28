//! Games and nights out on a single scrolling page.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::prelude::*;

fn darts() -> DartBoard {
    let mut d = DartBoard::new(128);
    d.set_visit(128, [16, 8]);
    d.set_value(40);
    d
}
macro_rules! games{
 ($($name:literal=>$model:expr),+ $(,)?)=>{
 const GAMES:&[(&str,glance::Make)]=&[
 $(($name,|size,state|Box::new($model.with_size(size).with_state(state)))),+
 ];
 };
}
games! {
 "pool"=>PoolTable::new((0.21,0.5),[(3,0.61,0.5),(8,0.7,0.4),(10,0.7,0.6),(1,0.8,0.27),(13,0.8,0.5),(6,0.8,0.73),(4,0.34,0.78)]),
 "darts"=>darts(),
 "bowling"=>BowlingLane::new([true,true,true,false,true,true,true,false,true,true]),
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide("Play", &glance::boards(GAMES), 748)
}
