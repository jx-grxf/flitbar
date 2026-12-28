//! `cargo run --release -p flitbar-index --example measure -- C:\ word word ...`
//! Scans a drive with the default exclusions of Flitbar and times searches. Prints no file names.

use std::time::Instant;

use flitbar_index::{Exclusions, FileQuery, Index, Progress, Speed, scan};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let root = arguments.next().expect("a drive such as C:\\");
    let exclusions = Exclusions::new(&["node_modules", ".git", "AppData", r"C:\Windows", r"C:\ProgramData"]);
    let started = Instant::now();
    let index = scan(&root, &exclusions, Speed::Fast, &Progress::default()).expect("a readable drive");
    println!("{} entries in {:.1?}", index.len(), started.elapsed());
    let mut saved = Vec::new();
    index.save(&mut saved).expect("memory");
    let started = Instant::now();
    Index::load(&mut saved.as_slice()).expect("what was just saved");
    println!("{:.1} MB, loaded in {:.1?}", saved.len() as f64 / 1e6, started.elapsed());
    for text in arguments {
        let query = FileQuery::new(&text, &std::env::var("USERPROFILE").unwrap_or_default()).expect("two letters");
        let mut times: Vec<_> = (0..15)
            .map(|_| {
                let started = Instant::now();
                let hits = index.search(&query, 30).len();
                (started.elapsed(), hits)
            })
            .collect();
        times.sort();
        println!("{text:?}: {} hits, median {:.1?}, worst {:.1?}", times[7].1, times[7].0, times[14].0);
    }
}
