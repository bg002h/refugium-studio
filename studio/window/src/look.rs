//! The edit the style buttons make, apart from the window so that a test can
//! make it too.

use studio_engine::flags::Shown;
use studio_engine::ops::{self, NewStyle, Outcome};
use studio_engine::own::{self, Aim};
use studio_engine::{Project, Result};

/// Set the style of the part at `address`, reached through `chain`, knowing the
/// words the running app shows, there and in the other copies of the part.
pub fn restyle(
    p: &Project,
    chain: &[String],
    address: &str,
    s: &NewStyle,
    everywhere: bool,
    shown: &[Shown],
    others: &[String],
) -> Result<Outcome> {
    own::here(p, chain, Aim::Look(address), |p, h| {
        ops::set_style_seen(p, &h.address(address), s, everywhere, shown, others)
    })
}
