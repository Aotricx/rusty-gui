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
 "climb"=>ClimbingWall::new([(0.2,0.94),(0.47,0.84),(0.6,0.67),(0.86,0.54),(0.61,0.43),(0.42,0.34),(0.16,0.19),(0.35,0.03)]),
 "race"=>RaceCircuit::new([(7,4.36),(12,4.22),(5,4.04),(10,3.86),(3,3.63)]),
 "pitch"=>FootballPitch::new([(1,0.06,0.5),(2,0.26,0.1),(4,0.22,0.37),(5,0.22,0.63),(3,0.26,0.9),(6,0.46,0.5),(8,0.58,0.23),(10,0.58,0.77),(7,0.82,0.12),(9,0.94,0.5),(11,0.82,0.88)]),
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide("Play", &glance::boards(GAMES), 748)
}
