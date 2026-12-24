//! Make a copy of every screen of a project and hold its picture against the
//! screen's own, one line for each. `scripts/studio-copy-look.sh` runs it on a
//! hidden display.
//!
//!   copy_look PROJECT_DIR OUT_DIR [SCREEN-ID ..]

use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [project, out, ids @ ..] = &a[..] else {
        return Err("copy_look PROJECT_DIR OUT_DIR [SCREEN-ID ..]".into());
    };
    let p = studio_engine::Project::open(Path::new(project)).map_err(|e| e.0)?;
    let out = Path::new(out);
    let (mut screens, mut bad) = (0, 0);
    println!("screen\tdiffers\tworst square\tnamed\tchanges\tproblem");
    studio_engine::shots::copies_alike(&p, ids, out, |a| {
        screens += 1;
        let ok = a.problem.is_none()
            && a.changes.is_empty()
            && a.off <= studio_engine::shots::ALIKE
            && a.spot <= studio_engine::shots::SPOT;
        bad += usize::from(!ok);
        println!(
            "{}\t{}.{}%\t{}%\t{}\t{}\t{}",
            a.id,
            a.off / 10,
            a.off % 10,
            a.spot,
            a.named.len(),
            a.changes.len(),
            a.problem.as_deref().unwrap_or("")
        );
        let said = a.named.iter().map(|l| format!("named: {l}\n"));
        let said: String = said
            .chain(a.changes.iter().map(|l| format!("change: {l}\n")))
            .collect();
        let _ = std::fs::write(out.join(format!("{}.txt", a.id.replace('/', "_"))), said);
    })
    .map_err(|e| e.0)?;
    println!("{screens} screens, {bad} not like their screen");
    if bad > 0 {
        std::process::exit(1);
    }
    Ok(())
}
